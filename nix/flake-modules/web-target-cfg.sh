# shellcheck shell=bash
# Exports the CARGO_CFG_* variables that cargo gives build scripts and
# nixpkgs' buildRustCrate leaves out, from rustc's cfg of the target
# (@target@): the atomics and the target features, comma-separated as
# cargo sets them. Sourced in a wasm crate's preConfigure (web.nix), and
# in wgpu's for the host (gpui.nix).
cfg=$(rustc --print cfg --target @target@)
values() {
  sed -n "s/^$1=\"\(.*\)\"\$/\1/p" <<<"$cfg" | paste -sd, -
}
CARGO_CFG_TARGET_HAS_ATOMIC=$(values target_has_atomic)
CARGO_CFG_TARGET_FEATURE=$(values target_feature)
export CARGO_CFG_TARGET_HAS_ATOMIC CARGO_CFG_TARGET_FEATURE
unset -f values
unset cfg
