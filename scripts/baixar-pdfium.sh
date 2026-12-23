#!/usr/bin/env bash
# Baixa a libpdfium oficial (build pré-compilado do projeto
# bblanchon/pdfium-binaries, sem V8) na versão pinada abaixo,
# confere o sha256 do tarball E o da lib extraída, e coloca:
#
#   <destino>/libpdfium.so     (o motor; ~8,0 MB)
#   <destino>/LICENSE          (licença do pacote bblanchon, MIT)
#   <destino>/licenses/…       (avisos dos componentes do PDFium)
#
# Uso: scripts/baixar-pdfium.sh [destino]
#      destino padrão: pdfium/ na raiz do repo (fora do git,
#      ver .gitignore — binário não se commita).
#
# O app carrega a lib em runtime procurando, nesta ordem:
# $BIGPDFEDITOR_PDFIUM, ao lado do executável,
# ../lib/bigpdfeditor/libpdfium.so, /usr/lib/bigpdfeditor/ e a
# lib do sistema. Rodando do clone, aponte a variável:
#   BIGPDFEDITOR_PDFIUM=$PWD/pdfium/libpdfium.so cargo run --release
# No tarball do lançamento ela vai em lib/bigpdfeditor/ (quem
# copia pra lá é o scripts/package_release.sh, chamando este).
#
# Ambiente (opcional):
#   BIGPDFEDITOR_PDFIUM_TARBALL  usa este .tgz local em vez de
#                                baixar (offline/CI com cache);
#                                o sha256 continua conferido.
#   BIGPDFEDITOR_PDFIUM_SHA256   sha256 esperado do tarball
#                                (só pra teste e pra atualizar o
#                                pin junto com a versão).
#
# Atualizar a versão: trocar PDFIUM_BUILD/PDFIUM_VERSAO e os dois
# sha256 (tarball e lib) de uma vez, conferindo o download novo.
set -euo pipefail

# Pin: PDFium 161.0.8218.0 (tag chromium/8218 do bblanchon).
PDFIUM_BUILD=8218
PDFIUM_VERSAO="161.0.8218.0"
PDFIUM_URL="https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/$PDFIUM_BUILD/pdfium-linux-x64.tgz"
PDFIUM_TARBALL_SHA256="56a043d7a70a28d990a6dad6a72c84f7587d41c5ed763c830da58e06e3fcbc3b"
PDFIUM_LIB_SHA256="b65f72ac27330bd778f737aa7f2db92d1749c67cda8e19a179d1328464e98aaa"
PDFIUM_LIB_TAMANHO=8365128

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DESTINO="${1:-$ROOT_DIR/pdfium}"
mkdir -p "$DESTINO"
DESTINO="$(cd "$DESTINO" && pwd)"

# Já baixada e íntegra: não baixa de novo.
if [[ -f "$DESTINO/libpdfium.so" && -d "$DESTINO/licenses" ]] \
   && [[ "$(sha256sum "$DESTINO/libpdfium.so" | cut -d' ' -f1)" == "$PDFIUM_LIB_SHA256" ]]; then
  echo "PDFium $PDFIUM_VERSAO já está em $DESTINO/libpdfium.so (sha256 conferido)."
  exit 0
fi

WORK_DIR="$(mktemp -d)"
trap 'rm -rf -- "$WORK_DIR"' EXIT
TARBALL="$WORK_DIR/pdfium-linux-x64.tgz"

if [[ -n "${BIGPDFEDITOR_PDFIUM_TARBALL:-}" ]]; then
  cp "$BIGPDFEDITOR_PDFIUM_TARBALL" "$TARBALL"
else
  echo "Baixando PDFium $PDFIUM_VERSAO de $PDFIUM_URL"
  if command -v curl >/dev/null; then
    curl -fsSL --retry 3 -o "$TARBALL" "$PDFIUM_URL"
  elif command -v wget >/dev/null; then
    wget -O "$TARBALL" "$PDFIUM_URL"
  else
    echo "Falta curl ou wget pra baixar o PDFium." >&2
    exit 1
  fi
fi

esperado="${BIGPDFEDITOR_PDFIUM_SHA256:-$PDFIUM_TARBALL_SHA256}"
obtido="$(sha256sum "$TARBALL" | cut -d' ' -f1)"
if [[ "$obtido" != "$esperado" ]]; then
  echo "sha256 do tarball do PDFium não confere:" >&2
  echo "  esperado: $esperado" >&2
  echo "  obtido:   $obtido" >&2
  exit 1
fi

# Extrai só o que o app e as licenças precisam (nada de include/).
tar -xzf "$TARBALL" -C "$WORK_DIR" lib/libpdfium.so LICENSE licenses
[[ -f "$WORK_DIR/lib/libpdfium.so" ]] || {
  echo "Tarball do PDFium sem lib/libpdfium.so." >&2; exit 1; }

# Com o pin oficial, a lib extraída também tem sha256/tamanho
# conhecidos; com tarball de teste (sha sobrescrito), não exige.
if [[ -z "${BIGPDFEDITOR_PDFIUM_SHA256:-}" ]]; then
  lib_sha="$(sha256sum "$WORK_DIR/lib/libpdfium.so" | cut -d' ' -f1)"
  lib_tam="$(stat -c%s "$WORK_DIR/lib/libpdfium.so")"
  if [[ "$lib_sha" != "$PDFIUM_LIB_SHA256" || "$lib_tam" != "$PDFIUM_LIB_TAMANHO" ]]; then
    echo "libpdfium.so extraída não confere (sha256 $lib_sha, $lib_tam bytes)." >&2
    exit 1
  fi
fi

install -m755 "$WORK_DIR/lib/libpdfium.so" "$DESTINO/libpdfium.so"
install -m644 "$WORK_DIR/LICENSE" "$DESTINO/LICENSE"
rm -rf "$DESTINO/licenses"
cp -r "$WORK_DIR/licenses" "$DESTINO/licenses"
chmod -R a+rX "$DESTINO/licenses"

echo "PDFium $PDFIUM_VERSAO em $DESTINO/libpdfium.so ($(stat -c%s "$DESTINO/libpdfium.so") bytes, sha256 conferido)."
