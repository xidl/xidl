use super::utils::{spawn_plugin, spawn_plugin_at, verify_engine_version};
use crate::error::{IdlcError, IdlcResult};
use crate::generate::BuiltinCodegen;
use crate::jsonrpc::{Artifact, CodegenInput, GenerateParams, PluginClient};
use crate::macros::log_info;
use crate::targets::Plugin;
use xidl_parser::hir::ParserProperties;

enum Inner {
    Builtin(Box<dyn BuiltinCodegen>),
    External(PluginClient),
}

/// One generator stage. Built-ins run in-process preserving typed errors;
/// external plugins speak the NDJSON stdio protocol.
pub struct CodegenSession {
    inner: Inner,
}

impl CodegenSession {
    /// Spawns a built-in backend or an external `xidl-<lang>` plugin.
    pub fn spawn(lang: &str) -> IdlcResult<Self> {
        Self::open(lang, None)
    }

    /// Spawns `lang`, using `executable` when a manifest plugin resolved one.
    pub(super) fn open(lang: &str, executable: Option<&std::path::Path>) -> IdlcResult<Self> {
        let plugin = Plugin::from(lang);
        let mut session = match plugin {
            Plugin::Custom(custom_lang) => Self::spawn_custom_session(&custom_lang, executable)?,
            plugin => Self::spawn_builtin_session(plugin)?,
        };
        verify_engine_version(session.get_engine_version())?;
        Ok(session)
    }

    pub(super) fn from_builtin(generator: Box<dyn BuiltinCodegen>) -> Self {
        Self {
            inner: Inner::Builtin(generator),
        }
    }

    /// Queries the engine semver requirement supported by this session.
    pub fn get_engine_version(&mut self) -> IdlcResult<String> {
        match &mut self.inner {
            Inner::Builtin(generator) => generator.get_engine_version(),
            Inner::External(client) => client.get_engine_version().map_err(IdlcError::from),
        }
    }

    /// Queries the parser and pipeline properties required by this session.
    pub fn get_properties(&mut self) -> IdlcResult<ParserProperties> {
        match &mut self.inner {
            Inner::Builtin(generator) => generator.get_properties(),
            Inner::External(client) => client
                .call("get_properties", serde_json::Value::Null)
                .map_err(IdlcError::from),
        }
    }

    /// Generates output or intermediate artifacts for `input`.
    pub fn generate(
        &mut self,
        input: CodegenInput,
        path: String,
        props: ParserProperties,
    ) -> IdlcResult<Vec<Artifact>> {
        match &mut self.inner {
            Inner::Builtin(generator) => generator.generate(input, path, props),
            Inner::External(client) => {
                let params = GenerateParams { input, path, props };
                client
                    .call("generate", serde_json::to_value(params)?)
                    .map_err(IdlcError::from)
            }
        }
    }

    /// Shuts down an external plugin child process if one is attached.
    pub fn finish(self) {
        match self.inner {
            Inner::Builtin(_) => {}
            Inner::External(mut client) => client.shutdown(),
        }
    }

    fn spawn_custom_session(lang: &str, executable: Option<&std::path::Path>) -> IdlcResult<Self> {
        let client = match executable {
            Some(path) => spawn_plugin_at(lang, path)?,
            None => {
                log_info!("{lang} is not a builtin supported language, try spawn xidl-{lang}");
                spawn_plugin(lang)?
            }
        };
        Ok(Self {
            inner: Inner::External(client),
        })
    }

    fn spawn_builtin_session(plugin: Plugin) -> IdlcResult<Self> {
        let Some(generator) = crate::generate::BuiltinRegistry::spawn(&plugin) else {
            return Err(IdlcError::rpc(format!(
                "generator {plugin:?} is unavailable in this build; enable its Cargo feature"
            )));
        };
        Ok(Self::from_builtin(generator))
    }
}
