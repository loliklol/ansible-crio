# Подключение к Kubernetes через Warpgate (для пользователей)

Тебе не нужны kubeconfig'и и токены от кластеров. Один вход в Warpgate — доступ
ко всем кластерам, на которые у тебя есть права. Доступ к namespace выдаёт
платформенная команда.

## 1. Получить настройки подключения

1. Открой веб-интерфейс Warpgate, залогинься.
2. На главной выбери нужный Kubernetes-таргет.
3. В диалоге нажми сгенерировать сертификат/credential — Warpgate отдаст готовый
   `kubeconfig` с уже подставленными данными.

Сохрани его, например, в `~/.kube/warpgate-<cluster>.yaml`, либо смержи в основной
`~/.kube/config`.

## 2. Подключиться

```bash
export KUBECONFIG=~/.kube/warpgate-<cluster>.yaml
kubectl get pods -n <твой-namespace>
```

Если контекстов несколько (несколько кластеров) — переключайся как обычно:

```bash
kubectl config get-contexts
kubectl config use-context <context>
# удобно: kubectx / kubie
```

Работает любой клиент, который ходит в Kubernetes API напрямую: `kubectl`,
`helm`, `k9s`, Lens и т.д. Дополнительный софт не нужен.

## 3. Что мне доступно

```bash
kubectl auth whoami          # покажет твой username и группы (роли Warpgate)
kubectl auth can-i --list -n <namespace>
```

Ты видишь только те namespace, на которые тебе выдали права. Кластерных прав
(nodes, все namespace) по умолчанию нет.

## Траблшутинг

- **`Forbidden` / `cannot list resource ... in namespace`** — нет RoleBinding на
  этот namespace. Запроси доступ у платформенной команды (укажи кластер +
  namespace + нужный уровень: read/write).
- **`Unauthorized` (401)** — протух credential из kubeconfig. Сгенерируй заново
  в Warpgate (шаг 1).
- **`auth whoami` показывает не тебя / нет групп** — проблема на стороне
  Warpgate-таргета (impersonation/роли), эскалируй платформенной команде.
- **TLS-ошибка на подключении** — устаревший CA в kubeconfig, перегенерируй.

## Чего НЕ делать

- Не передавай свой kubeconfig коллегам — он привязан к твоей личности, все
  действия логируются на тебя.
- Не нужно просить «сервис-аккаунт» или «токен кластера» — доступ выдаётся через
  роли Warpgate + namespace.
