# Онбординг команды / выдача доступа к namespace

Runbook на каждую команду или изменение доступа. Предполагается, что базовый
setup кластера уже сделан (см. admin-setup.md).

Модель: **роль в Warpgate == группа в K8s** (`Impersonate-Group`). Доступ к
namespace = `RoleBinding` этой группы.

## 1. Создать роль в Warpgate

Админ-UI → `Config` → `Roles` → роль с именем команды, например `team-a`.

> Имя роли попадёт в `Impersonate-Group`. Используй стабильные машинные имена
> (`team-a`, `payments-dev`), они же будут в RoleBinding.

## 2. Дать роли доступ к таргету кластера

В настройках Kubernetes-таргета добавь роль `team-a` в `allow_roles` — иначе
команда не увидит таргет.

## 3. Назначить людей на роль

Админ-UI → `Config` → `Users` → нужным людям выдать роль `team-a`.

## 4. Выдать RoleBinding'и на namespace

На каждый namespace, который команда должна видеть — один RoleBinding. Возьми
шаблон `deploy/rbac/30-rolebinding-team-example.yaml`.

Быстрый способ для набора namespace:

```bash
TEAM=team-a
ROLE=edit                      # view | edit | admin
NAMESPACES="ns-1 ns-2 ns-3 ns-4 ns-5"

for ns in $NAMESPACES; do
  kubectl create rolebinding "warpgate-${TEAM}-${ROLE}" \
    --clusterrole="${ROLE}" --group="${TEAM}" -n "${ns}" \
    --dry-run=client -o yaml | kubectl apply -f -
done
```

Уровни доступа (встроенные ClusterRole):
- `view` — только чтение;
- `edit` — чтение/запись ресурсов, без управления RBAC;
- `admin` — полный доступ в namespace, включая RBAC namespace.

## 5. Проверка от лица команды

```bash
kubectl --context <warpgate-context> auth can-i list pods -n ns-1     # yes
kubectl --context <warpgate-context> auth can-i list pods -n other    # no
```

## Снятие доступа

- Убрать namespace у команды: `kubectl delete rolebinding warpgate-team-a-edit -n ns-X`.
- Убрать человека: снять роль `team-a` у пользователя в Warpgate.
- Распустить команду: удалить RoleBinding'и + роль в Warpgate.

## Чеклист на команду

- [ ] роль `team-<x>` создана в Warpgate
- [ ] роль добавлена в `allow_roles` таргета
- [ ] люди назначены на роль
- [ ] RoleBinding'и на нужные namespace применены
- [ ] `auth can-i` подтверждает доступ только к своим namespace
