//! Anything the handle table can hold: a reactions scene or a flame scene.
//! Both fill the same buffers (draw commands, meshes, tick labels, readouts
//! text), so one set of pointer exports serves both.

use std::string::{String, ToString};
use std::vec::Vec;

use simbiguity_chemistry::ChemistryError;
use simbiguity_render::Mesh;

use crate::flame_kind::FlameChart;
use crate::flame_view::FlameView;
use crate::kind::Which;
use crate::view::View;

/// One running scene.
pub enum Running {
    /// A letter, a painting or a radium dial.
    Reactions(View),
    /// A candle or a lamp.
    Flame(FlameView),
}

impl Running {
    /// The flame scene, or `None` for a reactions scene.
    pub fn as_flame_mut(&mut self) -> Option<&mut FlameView> {
        match self {
            Running::Flame(f) => Some(f),
            Running::Reactions(_) => None,
        }
    }

    /// The reactions scene, or `None` for a flame scene.
    pub fn as_reactions_mut(&mut self) -> Option<&mut View> {
        match self {
            Running::Reactions(r) => Some(r),
            Running::Flame(_) => None,
        }
    }

    /// Runs `seconds` of simulated time; returns the steps taken.
    pub fn advance(&mut self, seconds: f64) -> Result<usize, ChemistryError> {
        match self {
            Running::Reactions(v) => v.advance(seconds),
            Running::Flame(v) => v.advance(seconds),
        }
    }

    /// Builds chart `chart` for a `width` × `height` canvas, or says which
    /// chart numbers this scene has.
    pub fn draw(&mut self, chart: u32, width: f64, height: f64) -> Result<(), String> {
        match self {
            Running::Reactions(v) => match Which::from_code(chart) {
                Some(which) => {
                    v.draw(which, width, height);
                    Ok(())
                }
                None => Err("chart must be 0 or 1".to_string()),
            },
            Running::Flame(v) => match FlameChart::from_code(chart) {
                Some(which) => {
                    v.draw(which, width, height);
                    Ok(())
                }
                None => Err("chart must be 0, 1 or 2".to_string()),
            },
        }
    }

    /// Writes the readouts JSON and returns its length in bytes.
    pub fn readouts(&mut self) -> usize {
        match self {
            Running::Reactions(v) => v.readouts().len(),
            Running::Flame(v) => v.readouts().len(),
        }
    }

    /// The readouts text last written.
    pub fn text(&self) -> &String {
        match self {
            Running::Reactions(v) => &v.text,
            Running::Flame(v) => &v.text,
        }
    }

    /// The last chart's draw commands.
    pub fn commands(&self) -> &Vec<u32> {
        match self {
            Running::Reactions(v) => &v.commands,
            Running::Flame(v) => &v.commands,
        }
    }

    /// The last chart's meshes.
    pub fn meshes(&self) -> &Vec<Mesh> {
        match self {
            Running::Reactions(v) => &v.meshes,
            Running::Flame(v) => &v.meshes,
        }
    }

    /// Mesh `i` of the last chart.
    pub fn mesh(&self, i: u32) -> Option<&Mesh> {
        self.meshes().get(i as usize)
    }

    /// The last chart's tick labels as JSON.
    pub fn labels(&self) -> &String {
        match self {
            Running::Reactions(v) => &v.labels,
            Running::Flame(v) => &v.labels,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flame_kind::FlameKind;
    use crate::kind::Kind;

    fn flame() -> Running {
        Running::Flame(FlameView::new(FlameKind::Door).unwrap())
    }

    fn letter() -> Running {
        Running::Reactions(View::new(Kind::Letter).unwrap())
    }

    /// Each kind of scene hands out only itself: a flame is not a reactions
    /// scene, and a reactions scene is not a flame.
    #[test]
    fn running_hands_out_only_its_own_kind() {
        assert!(flame().as_flame_mut().is_some());
        assert!(flame().as_reactions_mut().is_none());
        assert!(letter().as_reactions_mut().is_some());
        assert!(letter().as_flame_mut().is_none());
    }

    /// A flame scene has three charts and a reactions scene two; asking
    /// for one past the end says which numbers are allowed.
    #[test]
    fn running_draw_checks_the_chart_number() {
        let mut f = flame();
        assert_eq!(f.draw(2, 100.0, 100.0), Ok(()));
        assert_eq!(
            f.draw(3, 100.0, 100.0),
            Err("chart must be 0, 1 or 2".to_string())
        );
        let mut l = letter();
        assert_eq!(l.draw(1, 100.0, 100.0), Ok(()));
        assert_eq!(
            l.draw(2, 100.0, 100.0),
            Err("chart must be 0 or 1".to_string())
        );
    }

    /// Whichever kind it holds, the shared buffers fill the same way:
    /// steps run, a chart leaves commands, meshes and labels, and the
    /// readouts length is the text's.
    #[test]
    fn running_buffers_are_shared_by_both_kinds() {
        for mut r in [flame(), letter()] {
            assert!(r.advance(1.0).unwrap() > 0);
            r.draw(0, 200.0, 100.0).unwrap();
            assert!(!r.commands().is_empty());
            assert!(r.mesh(0).is_some());
            assert!(r.mesh(r.meshes().len() as u32).is_none());
            assert!(r.labels().starts_with('['));
            let len = r.readouts();
            assert_eq!(len, r.text().len());
        }
    }
}
