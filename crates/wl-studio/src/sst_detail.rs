//! Bounded, reproducible event and magnetic probes. Cycle 1 ends at samples[1].
use crate::{
    ac,
    sst::{Edge, Input, Output},
    sst_field::Cycle,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct Event {
    pub cycle: usize,
    pub record_us: f64,
    #[serde(flatten)]
    pub edge: Edge,
}

impl Output {
    /// Keep both sides of a discontinuity. Gate masks describe the limit on
    /// that side, with Q1 at bit 0. Records may therefore have equal times.
    pub fn events(&self, input: &Input, first: usize, count: usize) -> Result<Vec<Event>, String> {
        let stop = first.checked_add(count).ok_or("Invalid cycle range")?;
        if !(1..=256).contains(&count) || first == 0 || stop > self.samples.len() {
            return Err("Choose 1 to 256 consecutive DAB cycles within the record".into());
        }
        let mut events = Vec::new();
        for cycle in first..stop {
            let t = self.samples[cycle - 1].time_ms * 1000.;
            let end = self.samples[cycle].time_ms * 1000.;
            let edges = self.edges(input, cycle)?;
            let n = edges.len();
            for (i, edge) in edges.into_iter().enumerate() {
                let record_us = if i + 1 == n {
                    end
                } else {
                    (t + edge.time_us).clamp(t, end)
                };
                events.push(Event {
                    cycle,
                    record_us,
                    edge,
                });
            }
        }
        Ok(events)
    }
}

#[derive(Deserialize)]
#[serde(tag = "schema", deny_unknown_fields)]
enum Probe {
    #[serde(rename = "wl.sst-events.v1")]
    Timing {
        input: Input,
        first: usize,
        count: usize,
    },
    #[serde(rename = "wl.sst-field.v1")]
    Field {
        input: Input,
        cycle: usize,
        window: serde_json::Value,
        settings: ac::Settings,
    },
}

pub(crate) fn evaluate(value: serde_json::Value) -> Result<Vec<u8>, String> {
    match serde_json::from_value::<Probe>(value).map_err(|e| e.to_string())? {
        Probe::Timing {
            input,
            first,
            count,
        } => {
            if input.switching.is_none() {
                return Err("Gate timing requires the 12-switch model".into());
            }
            let out = input.solve(|_, _| true)?;
            let events = out.events(&input, first, count)?;
            #[derive(Serialize)]
            struct Trace {
                schema: &'static str,
                source: &'static str,
                events: Vec<Event>,
            }
            serde_json::to_vec(&Trace {
                schema: "wl.sst-event-results.v1",
                source: "simulation",
                events,
            })
            .map_err(|e| e.to_string())
        }
        Probe::Field {
            input,
            cycle,
            window,
            settings,
        } => {
            if cycle == 0 {
                return Err("Cycle numbers start at 1".into());
            }
            let out = input.solve(|_, _| true)?;
            let report = Cycle::at(&input, &out, cycle)?.solve(&window, settings, |_, _| true)?;
            serde_json::to_vec(&report).map_err(|e| e.to_string())
        }
    }
}

#[test]
fn switches_only_export_valid_windows_and_keep_shared_endpoints() {
    let input = Input {
        switching: Some(Default::default()),
        ..Default::default()
    };
    let out = input.solve(|_, _| true).unwrap();
    for (first, count) in [(0, 2), (1, 0), (1, 257), (usize::MAX, 1), (16000, 2)] {
        assert!(out.events(&input, first, count).is_err());
    }
    let end = out.events(&input, 15999, 2).unwrap();
    assert_eq!(end.last().unwrap().record_us, 160000.);
    let k = end.partition_point(|e| e.cycle == 15999);
    assert_eq!(end[k - 1].record_us, end[k].record_us);
    assert_eq!(end[k - 1].edge.primary_a, end[k].edge.primary_a);
    assert!(end
        .windows(2)
        .all(|pair| pair[1].record_us >= pair[0].record_us));
}
