use micro_ports::{HostCall, HostValue};

use crate::{ARGUMENTS, Call, NO_ROOM, State, Wiring};

pub(crate) struct Pin {
    id: u64,
    pub(crate) number: u32,
    output: bool,
}

impl<W: Wiring> State<W> {
    fn pin(&mut self, args: &[HostValue]) -> Result<&mut Pin, &'static str> {
        let Some(HostValue::Resource(id)) = args.first() else {
            return Err(ARGUMENTS);
        };
        self.pins
            .iter_mut()
            .find(|pin| pin.id == *id)
            .ok_or(ARGUMENTS)
    }

    fn flag(args: &[HostValue]) -> Result<bool, &'static str> {
        match args.get(1) {
            Some(HostValue::Bool(flag)) => Ok(*flag),
            _ => Err(ARGUMENTS),
        }
    }

    pub(crate) fn gpio_open(&mut self, args: &[HostValue]) -> Call {
        let [HostValue::Int(number)] = args else {
            return Err(ARGUMENTS);
        };
        let number = u32::try_from(*number)
            .ok()
            .filter(|n| *n < self.wiring.pin_count())
            .ok_or("no such pin")?;
        if self.pins.iter().any(|pin| pin.number == number) {
            return Err("the pin is already open");
        }
        self.pins.try_reserve(1).map_err(|_| NO_ROOM)?;
        let id = self.mint();
        self.pins.push(Pin {
            id,
            number,
            output: false,
        });
        Ok(HostCall::Done(HostValue::Resource(id)))
    }

    pub(crate) fn gpio_set_output(&mut self, args: &[HostValue]) -> Call {
        let output = Self::flag(args)?;
        let number = self.pin(args)?.number;
        self.wiring.direct(number, output)?;
        self.pin(args)?.output = output;
        Ok(HostCall::Done(HostValue::Void))
    }

    pub(crate) fn gpio_write(&mut self, args: &[HostValue]) -> Call {
        let high = Self::flag(args)?;
        let pin = self.pin(args)?;
        if !pin.output {
            return Err("the pin is not an output");
        }
        let number = pin.number;
        self.wiring.set_level(number, high);
        Ok(HostCall::Done(HostValue::Void))
    }

    pub(crate) fn gpio_read(&mut self, args: &[HostValue]) -> Call {
        let number = self.pin(args)?.number;
        Ok(HostCall::Done(HostValue::Bool(self.wiring.level(number))))
    }

    pub(crate) fn drop_pin(&mut self, id: u64) {
        if let Some(index) = self.pins.iter().position(|pin| pin.id == id) {
            let pin = self.pins.swap_remove(index);
            self.wiring.reset_pin(pin.number);
        }
    }
}
