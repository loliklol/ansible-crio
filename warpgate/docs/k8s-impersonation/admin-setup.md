# Setup (платформенная команда, один раз на кластер)

Предполагается, что Warpgate уже развёрнут. Шаги ниже включают k8s-доступ с
impersonation для одного кластера. Повторить для каждого кластера.

## 1. Включить Kubernetes-listener в Warpgate

В `warpgate.yaml`:

```yaml
kubernetes:
  enable: true
  listen: '[::]:8443'
  certificate: /var/lib/warpgate/tls.certificate.pem   # можно переиспользовать серт HTTP-листенера
  key: /var/lib/warpgate/tls.key.pem
```

Перезапустить Warpgate.

## 2. Завести апстрим-SA и базовый RBAC в кластере

```bash
kubectl apply -k warpgate/deploy/rbac
```

Накатит: namespace `warpgate`, ServiceAccount `warpgate-proxy`, его токен-Secret,
`ClusterRole`/`ClusterRoleBinding` `warpgate-impersonator` (право `impersonate`
на users/groups). RoleBinding'и команд сюда НЕ входят — см. onboard-team.md.

> Безопаснее ограничить, за кого можно выдавать себя — см. комментарий в
> `deploy/rbac/10-clusterrole-impersonator.yaml` (`resourceNames`).

## 3. Достать токен SA

```bash
kubectl get secret warpgate-proxy-token -n warpgate \
  -o jsonpath='{.data.token}' | base64 -d; echo
```

(или эфемерно: `kubectl create token warpgate-proxy -n warpgate --duration=8760h`)

CA-серт кластера, если нужен для проверки TLS:

```bash
kubectl get secret warpgate-proxy-token -n warpgate \
  -o jsonpath='{.data.ca\.crt}' | base64 -d
```

## 4. Создать Kubernetes-таргет в Warpgate

В админ-UI: `Config` → `Targets` → `Add target`, тип Kubernetes.
- `cluster_url` — адрес API кластера (apiserver), не Warpgate.
- Auth — `token`, вставить токен из шага 3.
- `allow_roles` — какие роли Warpgate видят таргет.

**Включить impersonation.** UI-чекбокса пока нет (см. IMPERSONATION_PATCH.md),
поэтому одним из способов:

- через `warpgate.yaml` (если таргет описан в конфиге) — добавить в блок таргета:
  ```yaml
  impersonate: true
  ```
- через admin API (если таргет в БД) — PATCH таргета, в `options` добавить
  `"impersonate": true`.

## 5. Проверка

С пользователем, у которого есть роль на таргет и RoleBinding в каком-то ns:

```bash
kubectl --context <warpgate-context> get pods -n <его-namespace>      # OK
kubectl --context <warpgate-context> get pods -n <чужой-namespace>    # Forbidden
kubectl --context <warpgate-context> get nodes                         # Forbidden (нет cluster-wide прав)
```

Проверить, что апстрим реально импер­сонирует:

```bash
kubectl --context <warpgate-context> auth whoami
# Username должен быть = username в Warpgate, Groups = его роли
```

## Чеклист

- [ ] k8s-listener включён, Warpgate перезапущен
- [ ] `kubectl apply -k warpgate/deploy/rbac` применён
- [ ] токен `warpgate-proxy` получен
- [ ] таргет создан, auth=token, `impersonate: true`
- [ ] `auth whoami` через таргет показывает реального юзера и его группы
