#!/usr/bin/env bash
set -euo pipefail

readonly expected_revision="eaae40f199c0a8827947afbc33227b6ba2f9d45c"
readonly probe_source="crates/pokeplatinum/src/nitro_fs_layout_probe.c"

if [[ -z "${NITROSDK_ROOT:-}" ]]; then
    printf 'Defina NITROSDK_ROOT para o checkout local do NitroSDK fixado por Platinum.\n' >&2
    exit 2
fi

if ! git -C "$NITROSDK_ROOT" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    printf 'NITROSDK_ROOT não é um checkout Git: %s\n' "$NITROSDK_ROOT" >&2
    exit 2
fi

actual_revision="$(git -C "$NITROSDK_ROOT" rev-parse HEAD)"
if [[ "$actual_revision" != "$expected_revision" ]]; then
    printf 'Revisão NitroSDK incorreta: %s (esperada %s).\n' "$actual_revision" "$expected_revision" >&2
    exit 2
fi

if ! command -v clang >/dev/null 2>&1; then
    printf 'Clang é necessário para compilar o probe para arm-none-eabi.\n' >&2
    exit 2
fi

test -f "$NITROSDK_ROOT/include/nitro/fs.h"
test -f "$NITROSDK_ROOT/include/nitro/fs/archive.h"
test -f "$NITROSDK_ROOT/include/nitro/fs/file.h"
test -f "$NITROSDK_ROOT/include/nitro/version.h"

clang \
    --target=arm-none-eabi \
    -std=c11 \
    -ffreestanding \
    -fsyntax-only \
    -I "$NITROSDK_ROOT/include" \
    "$probe_source"

printf 'ABI FSFile/FSArchive do NitroSDK %s validada para arm-none-eabi.\n' "$expected_revision"
