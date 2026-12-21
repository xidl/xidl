//! Shared plugin discovery and compiler compatibility checks.

use crate::error::{IdlcError, IdlcResult};
use crate::jsonrpc::{PluginClient, RpcError};
use semver::{Version, VersionReq};

pub(super) fn spawn_plugin(name: &str) -> IdlcResult<PluginClient> {
    PluginClient::spawn(&format!("xidl-{name}"))
        .map_err(|err| IdlcError::rpc(format!("cannot find plugin: {name}, {err}")))
}

pub(super) fn spawn_plugin_at(
    name: &str,
    executable: &std::path::Path,
) -> IdlcResult<PluginClient> {
    let Some(path) = executable.to_str() else {
        return Err(IdlcError::rpc(format!(
            "plugin `{name}` path {} is not valid UTF-8",
            executable.display()
        )));
    };
    PluginClient::spawn(path).map_err(|err| {
        IdlcError::rpc(format!(
            "cannot spawn plugin `{name}` at {}: {err}",
            executable.display()
        ))
    })
}

pub(super) fn verify_engine_version(requirement: Result<String, RpcError>) -> IdlcResult<()> {
    let engine_req = requirement.map_err(|err| IdlcError::rpc(err.to_string()))?;
    let req = VersionReq::parse(&engine_req).map_err(|err| {
        IdlcError::rpc(format!(
            "invalid engine version requirement \"{engine_req}\": {err}"
        ))
    })?;
    let version = Version::parse(env!("CARGO_PKG_VERSION")).map_err(|err| {
        IdlcError::rpc(format!(
            "invalid xidlc version \"{}\": {err}",
            env!("CARGO_PKG_VERSION")
        ))
    })?;
    if !req.matches(&version) {
        return Err(IdlcError::rpc(format!(
            "xidlc {version} is not compatible with engine requirement {engine_req}"
        )));
    }
    Ok(())
}
