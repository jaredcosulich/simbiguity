use alloc::vec::Vec;
use simbiguity_circuits::ComponentId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutError {
    UnplacedComponent,
    CellOccupied,
    DanglingWire,
    RouteTooShort,
    BufferTooShort,
    UnknownComponentKind,
    BadNodeId,
    TrailingWords,
    BadCoord,
    MismatchedTerminals,
}

impl LayoutError {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::UnplacedComponent => "a component left unplaced",
            Self::CellOccupied => "two parts in one cell",
            Self::DanglingWire => "a wire endpoint that isn't on a terminal",
            Self::RouteTooShort => "a route with fewer than 2 points",
            Self::BufferTooShort => "buffer too short",
            Self::UnknownComponentKind => "unknown component kind",
            Self::BadNodeId => "bad node id",
            Self::TrailingWords => "trailing words in buffer",
            Self::BadCoord => "coordinate out of bounds",
            Self::MismatchedTerminals => "wire endpoints do not match component terminals",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rotation {
    Deg0,
    Deg90,
    Deg180,
    Deg270,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartPlacement {
    pub component: ComponentId,
    pub cell: (i32, i32),
    pub rotation: Rotation,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireRoute {
    pub component: ComponentId,
    pub points: Vec<(i32, i32)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardLayout {
    pub parts: Vec<PartPlacement>,
    pub wires: Vec<WireRoute>,
}

impl BoardLayout {
    pub fn validate(&self, circuit: &simbiguity_circuits::Circuit) -> Result<(), LayoutError> {
        let mut placed = alloc::vec::Vec::new();
        let mut cells = alloc::vec::Vec::new();
        for p in &self.parts {
            placed.push(p.component);
            if cells.contains(&p.cell) {
                return Err(LayoutError::CellOccupied);
            }
            cells.push(p.cell);
        }
        for w in &self.wires {
            placed.push(w.component);
            if w.points.len() < 2 {
                return Err(LayoutError::RouteTooShort);
            }
            let start = w.points.first().ok_or(LayoutError::RouteTooShort)?;
            let end = w.points.last().ok_or(LayoutError::RouteTooShort)?;
            let p_start = self
                .parts
                .iter()
                .find(|p| &p.cell == start)
                .ok_or(LayoutError::DanglingWire)?;
            let p_end = self
                .parts
                .iter()
                .find(|p| &p.cell == end)
                .ok_or(LayoutError::DanglingWire)?;

            let term = |cid: ComponentId| -> alloc::vec::Vec<simbiguity_circuits::NodeId> {
                let p = &circuit.parts()[cid.index()];
                let mut nodes = alloc::vec![p.a, p.b];
                if let Some(c) = p.c {
                    nodes.push(c);
                }
                nodes
            };

            let wt = term(w.component);
            let ps_t = term(p_start.component);
            let pe_t = term(p_end.component);

            let wa = wt[0];
            let wb = wt[1];

            let matches_fwd = ps_t.contains(&wa) && pe_t.contains(&wb);
            let matches_rev = ps_t.contains(&wb) && pe_t.contains(&wa);
            if !matches_fwd && !matches_rev {
                return Err(LayoutError::MismatchedTerminals);
            }
        }
        placed.sort();
        placed.dedup();
        if placed.len() != circuit.parts().len() {
            return Err(LayoutError::UnplacedComponent);
        }
        Ok(())
    }

    pub fn unpack(words: &[u32]) -> Result<(simbiguity_circuits::Circuit, Self), LayoutError> {
        if words.len() < 2 {
            return Err(LayoutError::BufferTooShort);
        }
        let node_count = words[0] as usize;
        let num_parts = words[1] as usize;
        let mut c = simbiguity_circuits::Circuit::new();
        let mut nodes = alloc::vec::Vec::with_capacity(node_count);
        for _ in 0..node_count {
            nodes.push(c.node());
        }

        let mut parts = alloc::vec::Vec::new();
        let mut wires = alloc::vec::Vec::new();
        let mut pos = 2;

        let f64_from = |words: &[u32], i: usize| -> f64 {
            f64::from_bits((words[i] as u64) | ((words[i + 1] as u64) << 32))
        };

        let as_coord = |w: u32| -> Result<i32, LayoutError> {
            let v = w as i32;
            if !(-100..=100).contains(&v) {
                Err(LayoutError::BadCoord)
            } else {
                Ok(v)
            }
        };

        for _ in 0..num_parts {
            if pos >= words.len() {
                return Err(LayoutError::BufferTooShort);
            }
            let kind = words[pos];
            if pos + 3 > words.len() {
                return Err(LayoutError::BufferTooShort);
            }
            let a_idx = words[pos + 1] as usize;
            let b_idx = words[pos + 2] as usize;
            if a_idx >= node_count || b_idx >= node_count {
                return Err(LayoutError::BadNodeId);
            }
            let a = nodes[a_idx];
            let b = nodes[b_idx];

            match kind {
                1 => {
                    if pos + 8 > words.len() {
                        return Err(LayoutError::BufferTooShort);
                    }
                    let rotation = match words[pos + 5] {
                        0 => Rotation::Deg0,
                        1 => Rotation::Deg90,
                        2 => Rotation::Deg180,
                        _ => Rotation::Deg270,
                    };
                    let emf = f64_from(words, pos + 6);
                    let cid = c.add_battery(a, b, emf);
                    parts.push(PartPlacement {
                        component: cid,
                        cell: (as_coord(words[pos + 3])?, as_coord(words[pos + 4])?),
                        rotation,
                    });
                    pos += 8;
                }
                2 => {
                    if pos + 7 > words.len() {
                        return Err(LayoutError::BufferTooShort);
                    }
                    let rotation = match words[pos + 5] {
                        0 => Rotation::Deg0,
                        1 => Rotation::Deg90,
                        2 => Rotation::Deg180,
                        _ => Rotation::Deg270,
                    };
                    let cid = c.add_switch(a, b, words[pos + 6] != 0);
                    parts.push(PartPlacement {
                        component: cid,
                        cell: (as_coord(words[pos + 3])?, as_coord(words[pos + 4])?),
                        rotation,
                    });
                    pos += 7;
                }
                3 => {
                    if pos + 10 > words.len() {
                        return Err(LayoutError::BufferTooShort);
                    }
                    let rotation = match words[pos + 5] {
                        0 => Rotation::Deg0,
                        1 => Rotation::Deg90,
                        2 => Rotation::Deg180,
                        _ => Rotation::Deg270,
                    };
                    let volts = f64_from(words, pos + 6);
                    let watts = f64_from(words, pos + 8);
                    let cid = c.add_bulb(a, b, volts, watts);
                    parts.push(PartPlacement {
                        component: cid,
                        cell: (as_coord(words[pos + 3])?, as_coord(words[pos + 4])?),
                        rotation,
                    });
                    pos += 10;
                }
                4 => {
                    if pos + 4 > words.len() {
                        return Err(LayoutError::BufferTooShort);
                    }
                    let pts = words[pos + 3] as usize;
                    if pos + 4 + pts * 2 > words.len() {
                        return Err(LayoutError::BufferTooShort);
                    }
                    let cid = c.connect(a, b);
                    let mut points = alloc::vec::Vec::new();
                    for i in 0..pts {
                        points.push((
                            as_coord(words[pos + 4 + i * 2])?,
                            as_coord(words[pos + 5 + i * 2])?,
                        ));
                    }
                    wires.push(WireRoute {
                        component: cid,
                        points,
                    });
                    pos += 4 + pts * 2;
                }
                5 => {
                    if pos + 10 > words.len() {
                        return Err(LayoutError::BufferTooShort);
                    }
                    let rotation = match words[pos + 5] {
                        0 => Rotation::Deg0,
                        1 => Rotation::Deg90,
                        2 => Rotation::Deg180,
                        _ => Rotation::Deg270,
                    };
                    let saturation_amps = f64_from(words, pos + 6);
                    let emission = f64_from(words, pos + 8);
                    let cid = c.add_diode(a, b, saturation_amps, emission);
                    parts.push(PartPlacement {
                        component: cid,
                        cell: (as_coord(words[pos + 3])?, as_coord(words[pos + 4])?),
                        rotation,
                    });
                    pos += 10;
                }
                6 => {
                    if pos + 12 > words.len() {
                        return Err(LayoutError::BufferTooShort);
                    }
                    let rotation = match words[pos + 5] {
                        0 => Rotation::Deg0,
                        1 => Rotation::Deg90,
                        2 => Rotation::Deg180,
                        _ => Rotation::Deg270,
                    };
                    let rated_amps = f64_from(words, pos + 6);
                    let saturation_amps = f64_from(words, pos + 8);
                    let emission = f64_from(words, pos + 10);
                    let cid = c.add_led(a, b, "red", rated_amps, saturation_amps, emission);
                    parts.push(PartPlacement {
                        component: cid,
                        cell: (as_coord(words[pos + 3])?, as_coord(words[pos + 4])?),
                        rotation,
                    });
                    pos += 12;
                }
                7 => {
                    if pos + 15 > words.len() {
                        return Err(LayoutError::BufferTooShort);
                    }
                    let rotation = match words[pos + 5] {
                        0 => Rotation::Deg0,
                        1 => Rotation::Deg90,
                        2 => Rotation::Deg180,
                        _ => Rotation::Deg270,
                    };
                    let waveform = words[pos + 6] as u8;
                    let amplitude = f64_from(words, pos + 7);
                    let frequency = f64_from(words, pos + 9);
                    let phase = f64_from(words, pos + 11);
                    let offset = f64_from(words, pos + 13);
                    let cid =
                        c.add_signal_source(a, b, waveform, amplitude, frequency, phase, offset);
                    parts.push(PartPlacement {
                        component: cid,
                        cell: (as_coord(words[pos + 3])?, as_coord(words[pos + 4])?),
                        rotation,
                    });
                    pos += 15;
                }
                8 => {
                    if pos + 8 > words.len() {
                        return Err(LayoutError::BufferTooShort);
                    }
                    let rotation = match words[pos + 5] {
                        0 => Rotation::Deg0,
                        1 => Rotation::Deg90,
                        2 => Rotation::Deg180,
                        _ => Rotation::Deg270,
                    };
                    let r = f64_from(words, pos + 6);
                    let cid = c.add_resistor(a, b, r);
                    parts.push(PartPlacement {
                        component: cid,
                        cell: (as_coord(words[pos + 3])?, as_coord(words[pos + 4])?),
                        rotation,
                    });
                    pos += 8;
                }
                9 => {
                    if pos + 8 > words.len() {
                        return Err(LayoutError::BufferTooShort);
                    }
                    let rotation = match words[pos + 5] {
                        0 => Rotation::Deg0,
                        1 => Rotation::Deg90,
                        2 => Rotation::Deg180,
                        _ => Rotation::Deg270,
                    };
                    let f = f64_from(words, pos + 6);
                    let cid = c.add_capacitor(a, b, f);
                    parts.push(PartPlacement {
                        component: cid,
                        cell: (as_coord(words[pos + 3])?, as_coord(words[pos + 4])?),
                        rotation,
                    });
                    pos += 8;
                }
                10 => {
                    if pos + 8 > words.len() {
                        return Err(LayoutError::BufferTooShort);
                    }
                    let rotation = match words[pos + 5] {
                        0 => Rotation::Deg0,
                        1 => Rotation::Deg90,
                        2 => Rotation::Deg180,
                        _ => Rotation::Deg270,
                    };
                    let h = f64_from(words, pos + 6);
                    let cid = c.add_inductor(a, b, h);
                    parts.push(PartPlacement {
                        component: cid,
                        cell: (as_coord(words[pos + 3])?, as_coord(words[pos + 4])?),
                        rotation,
                    });
                    pos += 8;
                }
                11 => {
                    if pos + 14 > words.len() {
                        return Err(LayoutError::BufferTooShort);
                    }
                    let e_idx = words[pos + 6] as usize;
                    if e_idx >= node_count {
                        return Err(LayoutError::BadNodeId);
                    }
                    let e = nodes[e_idx];

                    let rotation = match words[pos + 5] {
                        0 => Rotation::Deg0,
                        1 => Rotation::Deg90,
                        2 => Rotation::Deg180,
                        _ => Rotation::Deg270,
                    };
                    let polarity = if words[pos + 7] != 0 {
                        simbiguity_circuits::component::Polarity::Pnp
                    } else {
                        simbiguity_circuits::component::Polarity::Npn
                    };
                    let saturation_amps = f64_from(words, pos + 8);
                    let beta_f = f64_from(words, pos + 10);
                    let beta_r = f64_from(words, pos + 12);
                    let cid = c.add_bjt(a, b, e, polarity, saturation_amps, beta_f, beta_r);
                    parts.push(PartPlacement {
                        component: cid,
                        cell: (as_coord(words[pos + 3])?, as_coord(words[pos + 4])?),
                        rotation,
                    });
                    pos += 14;
                }
                _ => return Err(LayoutError::UnknownComponentKind),
            }
        }
        if pos != words.len() {
            return Err(LayoutError::TrailingWords);
        }
        let layout = BoardLayout { parts, wires };
        layout.validate(&c)?;
        Ok((c, layout))
    }

    pub fn hello_layout(
        battery: ComponentId,
        switch: ComponentId,
        bulb: ComponentId,
        wires: [ComponentId; 3],
    ) -> Self {
        Self {
            parts: alloc::vec![
                PartPlacement {
                    component: battery,
                    cell: (-1, 0),
                    rotation: Rotation::Deg0
                },
                PartPlacement {
                    component: switch,
                    cell: (0, -1),
                    rotation: Rotation::Deg0
                },
                PartPlacement {
                    component: bulb,
                    cell: (1, 0),
                    rotation: Rotation::Deg0
                },
            ],
            wires: alloc::vec![
                WireRoute {
                    component: wires[0],
                    points: alloc::vec![(-1, 0), (0, -1)]
                },
                WireRoute {
                    component: wires[1],
                    points: alloc::vec![(0, -1), (1, 0)]
                },
                WireRoute {
                    component: wires[2],
                    points: alloc::vec![(1, 0), (-1, 0)]
                },
            ],
        }
    }
}

#[cfg(test)]
mod tests_board_layout {
    use super::*;
    /// Verifies the layout error correctly formats its error message string.
    #[test]
    fn test_layout_error_str() {
        assert_eq!(
            LayoutError::UnplacedComponent.as_str(),
            "a component left unplaced"
        );
        assert_eq!(LayoutError::CellOccupied.as_str(), "two parts in one cell");
        assert_eq!(
            LayoutError::DanglingWire.as_str(),
            "a wire endpoint that isn't on a terminal"
        );
        assert_eq!(
            LayoutError::RouteTooShort.as_str(),
            "a route with fewer than 2 points"
        );
        assert_eq!(LayoutError::BufferTooShort.as_str(), "buffer too short");
        assert_eq!(
            LayoutError::UnknownComponentKind.as_str(),
            "unknown component kind"
        );
        assert_eq!(LayoutError::BadNodeId.as_str(), "bad node id");
        assert_eq!(
            LayoutError::TrailingWords.as_str(),
            "trailing words in buffer"
        );
        assert_eq!(LayoutError::BadCoord.as_str(), "coordinate out of bounds");
        assert_eq!(
            LayoutError::MismatchedTerminals.as_str(),
            "wire endpoints do not match component terminals"
        );
    }

    /// Verifies that layout unpack detects buffer errors correctly.
    #[test]
    fn test_layout_unpack_errors() {
        let short_buf = [1];
        assert_eq!(
            BoardLayout::unpack(&short_buf).unwrap_err(),
            LayoutError::BufferTooShort
        );

        let bad_words = [100, 1, 9999, 0, 0];
        assert_eq!(
            BoardLayout::unpack(&bad_words).unwrap_err(),
            LayoutError::UnknownComponentKind
        );
    }

    /// Test unpacking all kinds
    #[test]
    fn test_unpack_all_kinds() {
        let mut buf = alloc::vec![2, 11];
        let mut x = 0;
        let mut add = |kind, extra: alloc::vec::Vec<u32>| {
            buf.push(kind); // kind
            buf.push(0); // a
            buf.push(1); // b
            if kind == 4 {
                buf.push(2); // pts=2
                buf.push(0);
                buf.push(0); // pt1
                buf.push(1);
                buf.push(0); // pt2
            } else {
                buf.push(x); // x
                buf.push(0); // z
                buf.push(0); // rot
                buf.extend(extra);
                x += 1;
            }
        };

        add(1, alloc::vec![0, 0]); // battery
        add(2, alloc::vec![0]); // switch
        add(3, alloc::vec![0, 0, 0, 0]); // bulb
        add(4, alloc::vec![]); // wire
        add(5, alloc::vec![0, 0, 0, 0]); // diode
        add(6, alloc::vec![0, 0, 0, 0, 0, 0]); // LED
        add(7, alloc::vec![0, 0, 0, 0, 0, 0, 0, 0, 0]); // signal
        add(8, alloc::vec![0, 0]); // resistor
        add(9, alloc::vec![0, 0]); // capacitor
        add(10, alloc::vec![0, 0]); // inductor
        add(11, alloc::vec![0, 0, 0, 0, 0, 0, 0, 0]); // BJT

        let (circ, layout) = BoardLayout::unpack(&buf).unwrap();
        assert_eq!(layout.parts.len(), 10);
        assert_eq!(layout.wires.len(), 1);
        assert_eq!(circ.parts().len(), 11);

        let _view = crate::CircuitView::from_layout(circ, layout);
    }

    /// Test layout validation errors
    #[test]
    fn test_validate_errors() {
        let mut c = simbiguity_circuits::Circuit::new();
        let n = c.node();
        let b1 = c.add_battery(n, n, 1.0);
        let w1 = c.connect(n, n);

        let mut l = BoardLayout {
            parts: alloc::vec![],
            wires: alloc::vec![],
        };
        // Unplaced
        assert_eq!(l.validate(&c).unwrap_err(), LayoutError::UnplacedComponent);

        // Occupied cell
        l.parts.push(PartPlacement {
            component: b1,
            cell: (0, 0),
            rotation: Rotation::Deg0,
        });
        l.parts.push(PartPlacement {
            component: w1,
            cell: (0, 0),
            rotation: Rotation::Deg0,
        });
        assert_eq!(l.validate(&c).unwrap_err(), LayoutError::CellOccupied);

        l.parts.pop(); // remove duplicate cell

        // Dangling wire (wire starts at (1, 1) where no part is)
        l.wires.push(WireRoute {
            component: w1,
            points: alloc::vec![(1, 1), (2, 2)],
        });
        assert_eq!(l.validate(&c).unwrap_err(), LayoutError::DanglingWire);

        // Route too short
        l.wires.clear();
        l.wires.push(WireRoute {
            component: w1,
            points: alloc::vec![(0, 0)],
        });
        assert_eq!(l.validate(&c).unwrap_err(), LayoutError::RouteTooShort);

        // Mismatched Terminals
        l.wires.clear();
        l.wires.push(WireRoute {
            component: w1,
            points: alloc::vec![(0, 0), (0, 0)],
        });
        // Since w1 nodes match b1 nodes (both are n, n), it won't be MismatchedTerminals here,
        // but if we add another part with different nodes...
        let n2 = c.node();
        let b2 = c.add_battery(n2, n2, 1.0);
        l.parts.push(PartPlacement {
            component: b2,
            cell: (1, 1),
            rotation: Rotation::Deg0,
        });
        // Wire between b1 and b2, but they don't share nodes!
        l.wires.clear();
        l.wires.push(WireRoute {
            component: w1,
            points: alloc::vec![(0, 0), (1, 1)],
        });
        assert_eq!(
            l.validate(&c).unwrap_err(),
            LayoutError::MismatchedTerminals
        );
    }
}
