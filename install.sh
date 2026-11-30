#!/bin/bash
# Compila tonycode y lo instala en ~/Applications/tonycode.app
set -e
cd "$(dirname "$0")"

if ! command -v cargo >/dev/null 2>&1; then
  if [ -x "$HOME/.cargo/bin/cargo" ]; then
    source "$HOME/.cargo/env"
  else
    echo "==> Rust no está instalado. Instalando rustup (perfil mínimo)..."
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
    source "$HOME/.cargo/env"
  fi
fi

echo "==> Compilando (la primera vez tarda unos minutos)..."
cargo build --release

APP="$HOME/Applications/tonycode.app"
echo "==> Creando $APP"
mkdir -p "$HOME/Applications"
./scripts/bundle.sh target/release/tonycode "$APP"

# Para que el app sepa dónde está el código fuente al actualizarse.
mkdir -p "$HOME/.tonycode"
pwd > "$HOME/.tonycode/source_dir"

echo "==> Listo: $APP"
if [ "$1" != "--no-open" ]; then open "$APP"; fi
