use std::collections::HashSet;

use crate::math::Vec2;

#[derive(Clone, Copy, Debug)]
pub enum PointerKind {
    Move,
    Down,
    Up,
    Wheel,
}

#[derive(Default, Debug)]
pub struct InputState {
    pub pointer: Vec2,
    pub pointer_ndc: Vec2,
    pub buttons: u8,
    pub wheel: f32,
    pub keys: HashSet<String>,
    pub clicked_this_frame: bool,
    pub click_pos: Vec2,
}

impl InputState {
    pub fn handle_pointer(
        &mut self,
        px: f32,
        py: f32,
        canvas_w: f32,
        canvas_h: f32,
        kind: PointerKind,
        button: i32,
    ) {
        self.pointer = Vec2::new(px, py);
        self.pointer_ndc = Vec2::new(
            (px / canvas_w) * 2.0 - 1.0,
            1.0 - (py / canvas_h) * 2.0,
        );
        match kind {
            PointerKind::Down => {
                if button >= 0 && button < 8 {
                    self.buttons |= 1 << button;
                }
                self.clicked_this_frame = true;
                self.click_pos = self.pointer_ndc;
            }
            PointerKind::Up => {
                if button >= 0 && button < 8 {
                    self.buttons &= !(1 << button);
                }
            }
            PointerKind::Move => {}
            PointerKind::Wheel => {
                self.wheel += py;
            }
        }
    }

    pub fn handle_key(&mut self, code: &str, down: bool) {
        if down {
            self.keys.insert(code.to_string());
        } else {
            self.keys.remove(code);
        }
    }

    pub fn end_frame(&mut self) {
        self.clicked_this_frame = false;
        self.wheel = 0.0;
    }

    pub fn is_down(&self, code: &str) -> bool {
        self.keys.contains(code)
    }

    pub fn button_down(&self, btn: u8) -> bool {
        self.buttons & (1 << btn) != 0
    }
}
