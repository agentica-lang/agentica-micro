//! `CLOSURE` and `CALL_VALUE` (18.4.5).

use micro_diag::Code;
use micro_value::Value;

use super::{Fault, Frame, INTERNAL, MAX_FRAMES, Vm, WRONG_TAG};

impl Vm<'_> {
    /// `R[a]` becomes the function `function` with a copy of `R[a..a+n]`, `n`
    /// being the captures of that function.
    pub(super) fn closure(&mut self, base: usize, a: usize, function: usize) -> Result<(), Fault> {
        let n = self.captures_of(function)?;
        let from = base.saturating_add(a);
        let held = self
            .state
            .registers
            .get(from..from.saturating_add(n))
            .ok_or(INTERNAL)?;
        let number = u32::try_from(function).map_err(|_| INTERNAL)?;
        let value = Value::try_function(number, held.iter().cloned())
            .map_err(|_| Code::RuntimeHeapLimit)?;
        *self.register_mut(base, a)? = value;
        Ok(())
    }

    /// Calls the function value `R[a]` with the `argc` arguments after it; the
    /// captures follow the parameters, and the result goes to `R[a]`.
    pub(super) fn call_value(&mut self, base: usize, a: usize, argc: usize) -> Result<(), Fault> {
        let value = self.register(base, a)?.clone();
        let at = base.saturating_add(a);
        self.enter(&value, at.saturating_add(1), at, argc, &[])
    }

    /// Pushes a frame for the function value `value` with its parameters at
    /// `new_base`: the `args` are written there first, or already are when
    /// `args` is empty. The captures follow the parameters.
    #[allow(
        clippy::disallowed_methods,
        reason = "frame and continuation slots are reserved before pushing"
    )]
    pub(super) fn enter(
        &mut self,
        value: &Value,
        new_base: usize,
        result: usize,
        argc: usize,
        args: &[Value],
    ) -> Result<(), Fault> {
        let (number, captured) = value.as_function().ok_or(WRONG_TAG)?;
        let function = usize::try_from(number).map_err(|_| INTERNAL)?;
        let callee = *self.program.functions.get(function).ok_or(INTERNAL)?;
        if usize::try_from(callee.params) != Ok(argc)
            || usize::try_from(callee.captures) != Ok(captured.len())
        {
            return Err(INTERNAL.into());
        }
        if self.depth() >= MAX_FRAMES {
            return Err(Code::RuntimeStackOverflow.into());
        }
        let registers = usize::try_from(callee.registers).map_err(|_| INTERNAL)?;
        let floor = self.state.registers.len();
        self.grow(new_base.saturating_add(registers))?;
        for (k, item) in args.iter().enumerate() {
            *self.register_mut(new_base, k)? = item.clone();
        }
        for (k, item) in captured.iter().enumerate() {
            *self.register_mut(new_base, argc.saturating_add(k))? = item.clone();
        }
        self.state
            .frames
            .try_reserve(1)
            .map_err(|_| Code::RuntimeHeapLimit)?;
        self.state.frames.push(Frame {
            function,
            pc: 0,
            base: new_base,
            result,
            floor,
            native: false,
            tail: false,
        });
        Ok(())
    }

    /// The frames that count toward `MAX_FRAMES`: native frames do not.
    pub(super) fn depth(&self) -> usize {
        self.state
            .frames
            .len()
            .saturating_sub(self.state.natives.len())
    }

    fn captures_of(&self, function: usize) -> Result<usize, Fault> {
        let function = self.program.functions.get(function).ok_or(INTERNAL)?;
        usize::try_from(function.captures).map_err(|_| INTERNAL.into())
    }
}
