# Warpgate — прозрачная impersonation для Kubernetes-таргетов

Форк `warp-tech/warpgate` (база: `main` @ `v0.23.4`, commit `11fdcbd`) с патчем,
который позволяет обслуживать **один** Kubernetes-таргет на кластер и раздавать
доступ к namespace per-user силами k8s RBAC, без заведения отдельного таргета/SA
на каждую комбинацию «пользователь × namespace».

## Идея

Раньше: 1 таргет = 1 кластер + 1 апстрим service account. Чтобы дать A пять
namespace, а B десять — плодили таргеты/SA-токены.

Теперь: таргет по-прежнему ходит в кластер настроенным апстрим-SA, но при
включённом `impersonate` добавляет к каждому запросу заголовки:

- `Impersonate-User: <warpgate-username>`
- `Impersonate-Group: <role>` — по одному на каждую роль пользователя в Warpgate

Дальше доступ решает **RBAC внутри кластера**. В audit-логе кластера виден
реальный человек. Покрыты и REST, и websocket (`exec`/`attach`/`logs`), т.к.
инъекция сделана в общем `create_authenticated_client`.

## Что изменено

- `warpgate-common/src/config/target.rs` — новое поле
  `TargetKubernetesOptions::impersonate: bool` (`#[serde(default)]`, по умолчанию
  `false`, обратная совместимость).
- `warpgate-protocol-kubernetes/src/server/auth.rs` —
  `create_authenticated_client` инжектит `Impersonate-*` через `default_headers`;
  helper `impersonation_groups` тянет роли пользователя из БД
  (active-assignments → имена ролей).

Готовый diff против upstream: `impersonation.patch`.

## Сборка

```bash
cargo build --release -p warpgate
# или проверка только k8s-крейта:
cargo check -p warpgate-protocol-kubernetes
```

Проверено: `cargo check -p warpgate-protocol-kubernetes` — `Finished`, без ошибок.

## Включение на таргете

UI-чекбокс намеренно НЕ добавлен (это правки Svelte
`CreateTarget.svelte`/`EditTarget.svelte` + регенерация OpenAPI TS-клиента —
отдельный скоуп; поле уже в OpenAPI-схеме). Пока включать так:

- **config-таргет** (`warpgate.yaml`): в блоке `kubernetes:` добавить
  `impersonate: true`.
- **DB-таргет**: PATCH через admin API, в `options` положить `"impersonate": true`
  (сериализуется в тот же JSON-blob).

## Документация для команд

- Обзор и навигация: [`docs/k8s-impersonation/README.md`](docs/k8s-impersonation/README.md)
- Setup кластера (платформа): [`docs/k8s-impersonation/admin-setup.md`](docs/k8s-impersonation/admin-setup.md)
- Онбординг команды: [`docs/k8s-impersonation/onboard-team.md`](docs/k8s-impersonation/onboard-team.md)
- Гайд пользователя: [`docs/k8s-impersonation/user-guide.md`](docs/k8s-impersonation/user-guide.md)
- Готовые RBAC-манифесты: [`deploy/rbac/`](deploy/rbac/) — `kubectl apply -k deploy/rbac`

## RBAC в кластере (один раз)

> Готовые манифесты: [`deploy/rbac/`](deploy/rbac/). Ниже — те же объекты инлайном.


```yaml
apiVersion: rbac.authorization.k8s.io/v1
kind: ClusterRole
metadata: { name: warpgate-impersonator }
rules:
- apiGroups: [""]
  resources: ["users", "groups"]
  verbs: ["impersonate"]
---
apiVersion: rbac.authorization.k8s.io/v1
kind: ClusterRoleBinding
metadata: { name: warpgate-impersonator }
roleRef: { apiGroup: rbac.authorization.k8s.io, kind: ClusterRole, name: warpgate-impersonator }
subjects:
- kind: ServiceAccount
  name: warpgate-proxy        # SA, чей token/cert стоит в таргете
  namespace: warpgate
---
# на каждый namespace: группе (= роль warpgate) или конкретному юзеру
apiVersion: rbac.authorization.k8s.io/v1
kind: RoleBinding
metadata: { name: team-a-edit, namespace: ns-1 }
roleRef: { apiGroup: rbac.authorization.k8s.io, kind: ClusterRole, name: edit }
subjects:
- kind: Group                 # имя = роль warpgate -> Impersonate-Group
  name: team-a
  apiGroup: rbac.authorization.k8s.io
# либо per-user:
# - kind: User
#   name: <warpgate-username> # = Impersonate-User
#   apiGroup: rbac.authorization.k8s.io
```

A → роль `team-a` → RoleBinding в 5 ns; B → `team-b` → в 10 ns. Один таргет,
ноль персональных SA-токенов, новый namespace = один RoleBinding.

## Подводные камни

- Апстрим-SA обязан иметь `impersonate` (ClusterRole выше), иначе K8s вернёт 403.
- Имена ролей Warpgate должны совпадать с `Group` в RoleBinding (или биндись на `User`).
- Не-ASCII в имени роли пропускается с предупреждением (HTTP-заголовки только ASCII).
