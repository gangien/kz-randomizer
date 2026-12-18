use crate::generator::Segment;
use crate::rng::Rng;
use crate::level::Level;

pub struct JumpContext<'a> {
    pub rng: &'a mut dyn Rng,
    pub segment: &'a Segment,
    pub level: &'a mut Level,
}
pub trait JumpGenerator {
    fn generate_jumps(&mut self, ctx: &mut JumpContext);
}