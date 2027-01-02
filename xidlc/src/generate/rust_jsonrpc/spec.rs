use crate::error::IdlcResult;
use crate::generate::rust_jsonrpc::definition::MergedJsonRpcBuilder;
use crate::generate::rust_jsonrpc::{JsonRpcRender, JsonRpcRenderOutput, JsonRpcRenderer};
use xidl_parser::jsonrpc_hir::JsonRpcHirDocument;

impl JsonRpcRender for JsonRpcHirDocument {
    fn render(&self, renderer: &JsonRpcRenderer) -> IdlcResult<JsonRpcRenderOutput> {
        let source = MergedJsonRpcBuilder::new(renderer, self)?.render(self)?;
        Ok(JsonRpcRenderOutput { source })
    }
}
