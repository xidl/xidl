//! A single lint invocation over the external plugin protocol.

use super::utils::{spawn_plugin, spawn_plugin_at, verify_engine_version};
use crate::error::{IdlcError, IdlcResult};
use crate::jsonrpc::{LintDiagnostic, LintParams, PluginClient};
use crate::library::PluginSession;

pub(crate) struct LinterSession<'a> {
    name: &'a str,
    client: PluginClient,
}

impl<'a> LinterSession<'a> {
    pub(crate) fn spawn(name: &'a str, plugins: &PluginSession) -> IdlcResult<Self> {
        let mut client = match plugins.executable(name)? {
            Some(path) => spawn_plugin_at(name, &path)?,
            None => spawn_plugin(name)?,
        };
        verify_engine_version(client.get_engine_version().map_err(IdlcError::from))
            .map_err(|err| IdlcError::rpc(format!("xidl-{name}: {err}")))?;
        Ok(Self { name, client })
    }

    pub(crate) fn lint(mut self, params: &LintParams) -> IdlcResult<Vec<LintDiagnostic>> {
        let diagnostics = self
            .client
            .call("lint", serde_json::to_value(params)?)
            .map_err(|err| IdlcError::rpc(format!("xidl-{} lint: {err}", self.name)))?;
        self.client.shutdown();
        Ok(diagnostics)
    }
}
