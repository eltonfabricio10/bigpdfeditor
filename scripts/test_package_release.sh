#!/usr/bin/env bash
# Simulação do empacotamento binário sem compilar de verdade: cargo
# e msgfmt dublês, fixture mínima (desktop, SVG do ícone, po) e
# conferência do layout do tarball (inclusive os PNG do ícone
# gerados do SVG), do .sha256 e da instalação em DESTDIR. Precisa
# de um rasterizador de SVG de verdade (rsvg-convert ou
# gdk-pixbuf-thumbnailer com loader SVG), igual ao empacotamento.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf -- "$WORK_DIR"' EXIT

fail() { echo "FAIL: $*" >&2; exit 1; }

# An isolated fixture avoids touching the project's target/dist or invoking Cargo.
PROJECT="$WORK_DIR/project with spaces"
mkdir -p "$PROJECT/scripts" "$PROJECT/data/applications" "$PROJECT/data/icons/hicolor/scalable/apps" \
  "$PROJECT/po" "$WORK_DIR/bin" "$WORK_DIR/caller"
cp "$ROOT_DIR/scripts/package_release.sh" "$PROJECT/scripts/"
cp "$ROOT_DIR/scripts/install-binary.sh" "$PROJECT/scripts/"
printf '[package]\nname = "bigpdfeditor"\nversion = "9.9.9"\n' > "$PROJECT/Cargo.toml"
printf 'fixture readme\n' > "$PROJECT/README.md"
printf 'fixture license\n' > "$PROJECT/LICENSE"
printf '[Desktop Entry]\nName=BigPDFEditor\n' \
  > "$PROJECT/data/applications/br.bigpdfeditor.Editor.desktop"
# Sem PNG de origem na fixture: os PNG do tarball têm de nascer do
# SVG. O SVG falso é válido e rasterizável (quadrado com margem,
# pra conferir dimensão e transparência do PNG gerado).
printf '<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512"><rect x="64" y="64" width="384" height="384" rx="64" fill="#0754d8"/></svg>\n' \
  > "$PROJECT/data/icons/hicolor/scalable/apps/br.bigpdfeditor.Editor.svg"
for lang in pt_BR es; do
  printf 'msgid ""\nmsgstr ""\n"Project-Id-Version: bigpdfeditor 0.1.0\\n"\n"PO-Revision-Date: 2026-12-22 00:00-0300\\n"\n"Last-Translator: teste\\n"\n"Language-Team: teste\\n"\n"Language: %s\\n"\n"MIME-Version: 1.0\\n"\n"Content-Type: text/plain; charset=UTF-8\\n"\n"Content-Transfer-Encoding: 8bit\\n"\n\nmsgid "Open"\nmsgstr "Abrir"\n' "$lang" \
    > "$PROJECT/po/$lang.po"
done

cat > "$WORK_DIR/bin/cargo" <<'MOCK'
#!/usr/bin/env bash
set -euo pipefail
[[ "$PWD" == "$EXPECTED_ROOT" ]] || exit 20
[[ "$#" == 7 ]] || exit 21
[[ "$1" == build && "$2" == --locked && "$3" == --release ]] || exit 22
[[ "$4" == --bin && "$5" == bigpdfeditor && "$6" == --target-dir ]] || exit 23
[[ "$7" == "$EXPECTED_ROOT/target" ]] || exit 24
printf '%s\n' "$@" > "$CARGO_CALL_LOG"
# A failed build must not package even a stale executable.
if [[ "${MOCK_CARGO_FAIL:-0}" == 1 ]]; then exit 42; fi
mkdir -p "$7/release"
printf 'mock executable\n' > "$7/release/bigpdfeditor"
chmod +x "$7/release/bigpdfeditor"
MOCK
chmod +x "$WORK_DIR/bin/cargo"

# msgfmt dublê: a simulação é do empacotamento, não do gettext (a
# CI confere os .po de verdade num passo próprio). Sem o dublê, o
# teste exigiria gettext instalado só pra gerar .mo de fixture.
cat > "$WORK_DIR/bin/msgfmt" <<'MOCK'
#!/usr/bin/env bash
set -euo pipefail
saida=""
entrada=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    -o) saida="$2"; shift 2 ;;
    --check) shift ;;
    *) entrada="$1"; shift ;;
  esac
done
[[ -n "$saida" && -f "$entrada" ]] || exit 30
printf 'mock mo\n' > "$saida"
MOCK
chmod +x "$WORK_DIR/bin/msgfmt"

export PATH="$WORK_DIR/bin:$PATH"
export EXPECTED_ROOT="$PROJECT"
export CARGO_CALL_LOG="$WORK_DIR/cargo-call.log"
# Deliberately conflicting: the script must use its explicit target directory.
export CARGO_TARGET_DIR="$WORK_DIR/wrong target"
cd "$WORK_DIR/caller"

BUNDLE="bigpdfeditor-9.9.9-linux-$(uname -m)"

check_bundle() {
    local destination="$1"
    local archive="$destination/$BUNDLE.tar.gz"
    [[ -f "$archive" ]] || fail "archive missing: $archive"
    (cd "$destination" && sha256sum -c "$BUNDLE.tar.gz.sha256" >/dev/null) \
      || fail "sha256 does not check: $archive"
    local listing
    listing="$(tar -tzf "$archive")"
    for entry in \
      "$BUNDLE/bin/bigpdfeditor" \
      "$BUNDLE/install.sh" \
      "$BUNDLE/share/applications/br.bigpdfeditor.Editor.desktop" \
      "$BUNDLE/share/icons/hicolor/scalable/apps/br.bigpdfeditor.Editor.svg" \
      "$BUNDLE/share/locale/pt_BR/LC_MESSAGES/bigpdfeditor.mo" \
      "$BUNDLE/share/locale/es/LC_MESSAGES/bigpdfeditor.mo" \
      "$BUNDLE/share/licenses/bigpdfeditor/LICENSE" \
      "$BUNDLE/share/doc/bigpdfeditor/README.md"; do
      grep -qx "$entry" <<<"$listing" || fail "missing in archive: $entry"
    done
    local size
    for size in 16 24 32 48 64 128 256 512; do
      grep -qx "$BUNDLE/share/icons/hicolor/${size}x${size}/apps/br.bigpdfeditor.Editor.png" \
        <<<"$listing" || fail "missing in archive: PNG ${size}x${size}"
    done
    rm -rf "$WORK_DIR/extracted"
    mkdir -p "$WORK_DIR/extracted"
    tar -xzf "$archive" -C "$WORK_DIR/extracted"
    # PNG gerados do SVG: assinatura PNG e dimensão exata no IHDR
    # (largura/altura big-endian nos bytes 16–23), sem depender de
    # ferramenta de imagem.
    for size in 16 24 32 48 64 128 256 512; do
      local png="$WORK_DIR/extracted/$BUNDLE/share/icons/hicolor/${size}x${size}/apps/br.bigpdfeditor.Editor.png"
      [[ -s "$png" ]] || fail "PNG ${size}x${size} missing/empty in archive"
      [[ "$(head -c 4 "$png")" == $'\x89PNG' ]] \
        || fail "PNG ${size}x${size} is not a PNG"
      local bytes largura altura
      # shellcheck disable=SC2207
      bytes=($(od -An -tu1 -j16 -N8 "$png"))
      largura=$((bytes[0] * 16777216 + bytes[1] * 65536 + bytes[2] * 256 + bytes[3]))
      altura=$((bytes[4] * 16777216 + bytes[5] * 65536 + bytes[6] * 256 + bytes[7]))
      [[ "$largura" == "$size" && "$altura" == "$size" ]] \
        || fail "PNG ${size}x${size} has dimension ${largura}x${altura}"
    done
    [[ -x "$WORK_DIR/extracted/$BUNDLE/bin/bigpdfeditor" ]] \
      || fail "binary not executable"
    cmp "$PROJECT/target/release/bigpdfeditor" \
      "$WORK_DIR/extracted/$BUNDLE/bin/bigpdfeditor"
    # Instalação simulada em DESTDIR, sem compilar.
    rm -rf "$WORK_DIR/destdir"
    DESTDIR="$WORK_DIR/destdir" \
      "$WORK_DIR/extracted/$BUNDLE/install.sh" >/dev/null
    [[ -x "$WORK_DIR/destdir/usr/bin/bigpdfeditor" ]] \
      || fail "DESTDIR: binary missing/not executable"
    [[ -f "$WORK_DIR/destdir/usr/share/applications/br.bigpdfeditor.Editor.desktop" ]] \
      || fail "DESTDIR: .desktop missing"
    [[ -f "$WORK_DIR/destdir/usr/share/icons/hicolor/scalable/apps/br.bigpdfeditor.Editor.svg" ]] \
      || fail "DESTDIR: icon missing"
    [[ -f "$WORK_DIR/destdir/usr/share/icons/hicolor/512x512/apps/br.bigpdfeditor.Editor.png" ]] \
      || fail "DESTDIR: PNG icon missing"
    [[ -f "$WORK_DIR/destdir/usr/share/locale/pt_BR/LC_MESSAGES/bigpdfeditor.mo" ]] \
      || fail "DESTDIR: .mo missing"
    [[ -f "$WORK_DIR/destdir/usr/share/licenses/bigpdfeditor/LICENSE" ]] \
      || fail "DESTDIR: license missing"
}

DIST_DIR='relative output/release' bash "$PROJECT/scripts/package_release.sh" >/dev/null
check_bundle "$WORK_DIR/caller/relative output/release"
[[ ! -e "$PROJECT/relative output" ]] || fail "relative destination resolved after cd"
[[ ! -e "$CARGO_TARGET_DIR" ]] || fail "CARGO_TARGET_DIR overrode explicit target"
echo 'PASS: relative destination, spaces, --locked, explicit target-dir, layout, sha256, DESTDIR install'

DIST_DIR="$WORK_DIR/absolute output" bash "$PROJECT/scripts/package_release.sh" >/dev/null
check_bundle "$WORK_DIR/absolute output"
echo 'PASS: absolute destination'

# Do not let an inherited DIST_DIR prevent testing the default.
env -u DIST_DIR bash "$PROJECT/scripts/package_release.sh" >/dev/null
check_bundle "$PROJECT/dist"
echo 'PASS: default destination'

if MOCK_CARGO_FAIL=1 DIST_DIR="$WORK_DIR/failed output" bash "$PROJECT/scripts/package_release.sh" >/dev/null 2>&1; then
    fail 'failed Cargo build reported success'
fi
[[ ! -e "$WORK_DIR/failed output/$BUNDLE.tar.gz" ]] || fail 'archive produced after failure'
echo 'PASS: failed build stops packaging (even with a stale binary)'
