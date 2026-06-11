use anyhow::Context;
use poem::Request;
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, QueryFilter, Set};
use time::OffsetDateTime;
use tracing::{debug, warn};
use warpgate_aws::EksClusterInfo;
use warpgate_ca::{deserialize_certificate, serialize_certificate_serial};
use warpgate_common::auth::AuthStateUserInfo;
use warpgate_common::{Target, TargetKubernetesOptions, TargetOptions, User};
use warpgate_core::{ConfigProvider, Services};
use warpgate_db_entities::{CertificateCredential, CertificateRevocation};

use crate::server::client_certs::RequestCertificateExt;

pub async fn authenticate_and_get_target(
    req: &Request,
    target_name: &str,
    services: &Services,
) -> poem::Result<(AuthStateUserInfo, Target)> {
    // Check for Bearer token authentication (API tokens)
    if let Some(auth_header) = req.headers().get("authorization")
        && let Ok(auth_str) = auth_header.to_str()
        && let Some(token) = auth_str.strip_prefix("Bearer ")
    {
        let mut config_provider = services.config_provider.lock().await;
        if let Ok(Some(user)) = config_provider.validate_api_token(token).await {
            // Look up the specific target by name from the URL
            let targets = config_provider
                .list_targets()
                .await
                .context("listing targets")?;

            // Find the target with the specified name
            for target in targets {
                if target.name == target_name
                    && matches!(target.options, TargetOptions::Kubernetes(_))
                {
                    if config_provider
                        .authorize_target(&user.username, &target.name)
                        .await
                        .unwrap_or(false)
                    {
                        return Ok(((&user).into(), target));
                    }
                    return Err(poem::Error::from_string(
                        format!("Access denied to target: {target_name}"),
                        poem::http::StatusCode::FORBIDDEN,
                    ));
                }
            }

            return Err(poem::Error::from_string(
                format!("Kubernetes target not found: {target_name}"),
                poem::http::StatusCode::NOT_FOUND,
            ));
        }
    }

    // Check for client certificate authentication
    // Use certificate extracted by middleware if present
    if let Some(client_cert) = req.client_certificate() {
        debug!("Found client certificate from middleware, validating against database");

        match validate_client_certificate(&client_cert.der_bytes, services).await {
            Ok(Some(user_info)) => {
                // Look up the specific target by name from the URL
                let mut config_provider = services.config_provider.lock().await;
                let targets = config_provider
                    .list_targets()
                    .await
                    .context("listing targets")?;

                // Find the target with the specified name
                for target in targets {
                    if target.name == target_name
                        && matches!(target.options, TargetOptions::Kubernetes(_))
                    {
                        if config_provider
                            .authorize_target(&user_info.username, &target.name)
                            .await
                            .unwrap_or(false)
                        {
                            return Ok((user_info, target));
                        }
                        return Err(poem::Error::from_string(
                            format!("Access denied to target: {target_name}"),
                            poem::http::StatusCode::FORBIDDEN,
                        ));
                    }
                }

                return Err(poem::Error::from_string(
                    format!("Kubernetes target not found: {target_name}"),
                    poem::http::StatusCode::NOT_FOUND,
                ));
            }
            Ok(None) => {
                debug!("Client certificate provided but not found in database");
            }
            Err(e) => {
                warn!(error = %e, "Error validating client certificate");
            }
        }
    } else {
        debug!("No client certificate provided in TLS connection");
    }

    // Return unauthorized if no valid authentication found
    Err(poem::Error::from_string(
        "Unauthorized: Please provide either a valid Bearer token or a client certificate",
        poem::http::StatusCode::UNAUTHORIZED,
    ))
}

pub async fn create_authenticated_client(
    k8s_options: &TargetKubernetesOptions,
    auth_user: Option<&String>,
    services: &Services,
) -> anyhow::Result<reqwest::ClientBuilder> {
    debug!(
        server_url = ?k8s_options.cluster_url,
        auth_kind = ?k8s_options.auth,
        tls_config = ?k8s_options.tls,
        "Creating authenticated Kubernetes client"
    );

    // Create HTTP client with the configuration
    let mut client_builder = reqwest::Client::builder();

    if !k8s_options.tls.verify {
        client_builder = client_builder.danger_accept_invalid_certs(true);
    }

    let mut headers = reqwest::header::HeaderMap::new();

    // Transparently impersonate the Warpgate user (and their roles as K8s
    // groups) so a single upstream service account + in-cluster RBAC can scope
    // access per user/namespace. See `TargetKubernetesOptions::impersonate`.
    if k8s_options.impersonate {
        if let Some(username) = auth_user {
            headers.insert(
                "Impersonate-User",
                reqwest::header::HeaderValue::from_str(username)
                    .context("setting Impersonate-User header")?,
            );
            for group in impersonation_groups(username, services).await? {
                match reqwest::header::HeaderValue::from_str(&group) {
                    Ok(value) => {
                        headers.append("Impersonate-Group", value);
                    }
                    Err(e) => {
                        warn!(role = group, error = ?e, "Skipping non-ASCII role as Impersonate-Group");
                    }
                }
            }
        } else {
            warn!("Impersonation enabled but no authenticated Warpgate user is available");
        }
    }

    match &k8s_options.auth {
        warpgate_common::KubernetesTargetAuth::Token(auth) => {
            headers.insert(
                reqwest::header::AUTHORIZATION,
                reqwest::header::HeaderValue::from_str(&format!(
                    "Bearer {}",
                    auth.token.expose_secret()
                ))
                .context("setting Authorization header")?,
            );
        }
        warpgate_common::KubernetesTargetAuth::Certificate(auth) => {
            // Expect PEM certificate and PEM private key in the auth config
            // Combine into a single PEM bundle for reqwest::Identity
            let cert_pem = auth.certificate.expose_secret();
            let key_pem = auth.private_key.expose_secret();
            let pem_bundle = format!(
                "{}\n{}\n",
                cert_pem.trim_end_matches('\n'),
                key_pem.trim_end_matches('\n')
            );

            let identity = reqwest::Identity::from_pem(pem_bundle.as_bytes())
                .context("Invalid client certificate/key for Kubernetes upstream")?;
            client_builder = client_builder.identity(identity);
        }
        warpgate_common::KubernetesTargetAuth::IamRole(_) => {
            // EKS IAM role authentication: generate a token from the cluster URL
            let EksClusterInfo { name, region } =
                warpgate_aws::find_eks_cluster_by_url(&k8s_options.cluster_url)
                    .await
                    .context("EKS cluster lookup")?;

            let token = warpgate_aws::generate_eks_token(&name, &region)
                .await
                .context("EKS token generation")?;

            headers.insert(
                reqwest::header::AUTHORIZATION,
                reqwest::header::HeaderValue::from_str(&format!("Bearer {token}"))
                    .context("setting Authorization header for EKS token")?,
            );
        }
    }

    client_builder = client_builder.default_headers(headers);

    Ok(client_builder)
}

/// Fetch the Warpgate role names assigned to a user, sent to the upstream
/// Kubernetes API as `Impersonate-Group` headers when impersonation is enabled.
async fn impersonation_groups(username: &str, services: &Services) -> anyhow::Result<Vec<String>> {
    use warpgate_db_entities::{Role, User, UserRoleAssignment};

    let db = services.db.lock().await;

    let Some(user_model) = User::Entity::find()
        .filter(User::Column::Username.eq(username))
        .one(&*db)
        .await?
    else {
        return Ok(vec![]);
    };

    let assignments = UserRoleAssignment::Entity::find_active()
        .filter(UserRoleAssignment::Column::UserId.eq(user_model.id))
        .all(&*db)
        .await?;

    let role_ids = assignments.iter().map(|a| a.role_id).collect::<Vec<_>>();
    if role_ids.is_empty() {
        return Ok(vec![]);
    }

    let roles = Role::Entity::find()
        .filter(Role::Column::Id.is_in(role_ids))
        .all(&*db)
        .await?;

    Ok(roles.into_iter().map(|r| r.name).collect())
}

// Helper function to validate client certificate against database
pub async fn validate_client_certificate(
    cert_der: &[u8],
    services: &Services,
) -> anyhow::Result<Option<AuthStateUserInfo>> {
    // Convert DER to PEM format for comparison
    let cert_pem = der_to_pem(cert_der);

    let db = services.db.lock().await;

    // Check if certificate is revoked (by serial number)
    let cert = deserialize_certificate(&cert_pem)?;
    let serial_b64 = serialize_certificate_serial(&cert);
    if CertificateRevocation::Entity::find()
        .filter(CertificateRevocation::Column::SerialNumberBase64.eq(&serial_b64))
        .one(&*db)
        .await?
        .is_some()
    {
        warn!(serial = %serial_b64, "Client certificate is revoked");
        return Ok(None);
    }

    // Find all certificate credentials and match against the provided certificate
    let cert_credentials = CertificateCredential::Entity::find()
        .find_with_related(warpgate_db_entities::User::Entity)
        .all(&*db)
        .await?;

    for (cert_credential, users) in cert_credentials {
        if let Some(user) = users.into_iter().next() {
            // Normalize both certificates for comparison
            let stored_cert = normalize_certificate_pem(&cert_credential.certificate_pem);
            let provided_cert = normalize_certificate_pem(&cert_pem);

            if stored_cert == provided_cert {
                debug!(
                    user = user.username,
                    cert_label = cert_credential.label,
                    "Client certificate validated for user"
                );

                // Update last_used timestamp
                let mut active_model: CertificateCredential::ActiveModel = cert_credential.into();
                active_model.last_used = Set(Some(OffsetDateTime::now_utc()));
                if let Err(e) = active_model.update(&*db).await {
                    warn!("Failed to update certificate last_used timestamp: {}", e);
                }

                return Ok(Some((&User::try_from(user)?).into()));
            }
        }
    }

    Ok(None)
}

fn der_to_pem(der_bytes: &[u8]) -> String {
    use base64::Engine as _;
    use base64::engine::general_purpose;
    let cert_b64 = general_purpose::STANDARD.encode(der_bytes);
    let cert_lines: Vec<String> = cert_b64
        .chars()
        .collect::<Vec<char>>()
        .chunks(64)
        .map(|chunk| chunk.iter().collect::<String>())
        .collect();

    format!(
        "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----",
        cert_lines.join("\n")
    )
}

fn normalize_certificate_pem(pem: &str) -> String {
    pem.lines()
        .filter(|line| !line.starts_with("-----"))
        .collect::<Vec<&str>>()
        .join("")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}
