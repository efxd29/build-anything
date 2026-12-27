// The Azure app id is injected at build time through the
// MINECRAFT_MSA_CLIENT_ID environment variable (a GitHub Actions
// repository variable, never committed). Cargo does not track
// option_env! changes by itself, so declare the dependency here:
// changing the variable must rebuild the shell with the new id.
fn main() {
    println!("cargo:rerun-if-env-changed=MINECRAFT_MSA_CLIENT_ID");
}
