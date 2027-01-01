//! The functions of the host module `AndroidCanvas`
//! (`canvas-android/src/canvas.agc`), for the targets that run the programs of
//! Android. The widgets are of `micro-android` alone.

use micro_ports::{HostFunction, HostReturn, HostType, HostValue};

use crate::canvas::Call;

pub const NO_SCREEN: &str = "only the first VM has the screen";

pub type Handler<'a> = &'a dyn Fn(Vec<HostValue>) -> Call;

/// In the order `tree`, `same_tree`, `widget`, `keyboard` and `vulkan`.
pub fn functions<'a>(calls: [Handler<'a>; 5]) -> [HostFunction<'a>; 5] {
    use HostType::{Bool, Int, String, Void};
    let function = |key, params, returns, call| HostFunction {
        key,
        params,
        returns: HostReturn::Value(returns),
        call,
    };
    [
        function("AndroidCanvas.tree", &[Int], Int, calls[0]),
        function("AndroidCanvas.same_tree", &[Int], Int, calls[1]),
        function(
            "AndroidCanvas.widget",
            &[Int, Int, Int, Int, HostType::List(&String)],
            Void,
            calls[2],
        ),
        function("AndroidCanvas.keyboard", &[Bool], Void, calls[3]),
        function("AndroidCanvas.vulkan", &[Bool], Bool, calls[4]),
    ]
}
