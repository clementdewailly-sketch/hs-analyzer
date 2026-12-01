//! Enregistre chaque tour (taverne, actions, board, combat) dans un fichier JSON Lines par
//! partie. C'est la base des futurs debriefs et du réglage du conseiller.

use std::io::Write;
use std::path::PathBuf;

use serde_json::json;

use super::{now_ms, Ctx, Plugin};
use crate::bg::BgEvent;

pub struct Recorder {
    file: Option<PathBuf>,
}

impl Recorder {
    pub fn new() -> Self {
        Recorder { file: None }
    }

    fn open(&mut self, ctx: &Ctx) {
        self.file = ctx.record_dir.map(|d| {
            let _ = std::fs::create_dir_all(d);
            d.join(format!("partie_{}.jsonl", now_ms()))
        });
    }

    fn write(&self, line: serde_json::Value) {
        let Some(path) = &self.file else { return };
        let res = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut f| writeln!(f, "{line}"));
        if let Err(e) = res {
            log::warn!("Enregistrement de la partie impossible ({}) : {e}", path.display());
        }
    }
}

impl Default for Recorder {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for Recorder {
    fn name(&self) -> &'static str {
        "recorder"
    }
    fn title(&self) -> &'static str {
        "Enregistrement des parties"
    }

    fn on_event(&mut self, ev: &BgEvent, ctx: &mut Ctx) {
        // Pendant le rattrapage d'un vieux log, on n'écrit rien (la partie est déjà passée).
        if !ctx.live {
            if matches!(ev, BgEvent::GameStart) {
                self.file = None;
            }
            return;
        }
        match ev {
            BgEvent::GameStart => {
                self.open(ctx);
                self.write(json!({ "type": "game_start", "ts": now_ms(), "game_type": ctx.game.game_type }));
            }
            BgEvent::TurnRecorded(r) => {
                // App lancée en cours de partie : on enregistre la suite.
                if self.file.is_none() {
                    self.open(ctx);
                    self.write(json!({ "type": "game_start", "ts": now_ms(), "game_type": ctx.game.game_type, "joined_late": true }));
                }
                self.write(json!({ "type": "turn", "turn": r }));
            }
            BgEvent::GameEnd { place } => {
                self.write(json!({ "type": "game_end", "ts": now_ms(), "place": place }));
                self.file = None;
            }
            _ => {}
        }
    }
}
