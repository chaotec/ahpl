#!/bin/sh
# Build and boot the AHPL bare-metal kernel on QEMU virt (arm64).
set -e
cd "$(dirname "$0")/.."
./target/release/ahpl build examples/os/ahpl.ahpl --target arm64-baremetal -o /tmp/ahpl-os.bin
exec qemu-system-aarch64 -M virt -cpu cortex-a72 -display none -serial stdio -monitor none -kernel /tmp/ahpl-os.bin
