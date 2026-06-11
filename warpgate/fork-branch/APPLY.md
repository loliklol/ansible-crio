# Ветка с изменениями для loliklol/warpgate

Я подготовил ветку `cursor/k8s-impersonation-516d` поверх текущего HEAD форка
(`54e6e29`) и проверил, что она компилируется (`cargo check -p
warpgate-protocol-kubernetes` → `Finished`). Запушить напрямую в форк не смог:
токен этой сессии имеет к `loliklol/warpgate` только read (push → 403).

Здесь два способа залить ветку в свой форк. Оба дают одинаковые 2 коммита.

## Вариант A — git am (патчи)

```bash
git clone https://github.com/loliklol/warpgate && cd warpgate
git checkout 54e6e29              # та же база; можно и от свежего main, см. ниже
git checkout -b feat/k8s-impersonation
git am /path/to/fork-branch/0001-*.patch /path/to/fork-branch/0002-*.patch
git push -u origin feat/k8s-impersonation
```

## Вариант B — git bundle (целиком ветка с историей)

```bash
cd warpgate   # твой клон форка
git fetch /path/to/fork-branch/k8s-impersonation.bundle \
  cursor/k8s-impersonation-516d:feat/k8s-impersonation
git push -u origin feat/k8s-impersonation
```

## Если форк ушёл вперёд относительно 54e6e29

Патчи трогают только:
- `warpgate-common/src/config/target.rs` (поле `impersonate`)
- `warpgate-protocol-kubernetes/src/server/auth.rs` (инъекция заголовков + helper)

Контекст совпадает байт-в-байт с upstream, так что `git am -3` подхватит даже
при сдвигах. Доки/манифесты (`docs/`, `deploy/`) конфликтов не дают.

```bash
git am -3 0001-*.patch 0002-*.patch
```

## Чтобы я мог запушить сам

Дай Cursor GitHub App **write** на `loliklol/warpgate` (Settings → GitHub Apps →
Cursor → Repository access → добавить warpgate с правом на запись) — тогда в
следующем заходе запушу ветку напрямую.

## Что в ветке

1. `feat(k8s): transparent Warpgate user impersonation on Kubernetes targets`
2. `docs(k8s): impersonation RBAC manifests + team-facing guides`
