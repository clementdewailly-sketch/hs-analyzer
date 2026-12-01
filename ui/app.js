"use strict";
// Interface : reçoit l'état du moteur (événement « payload ») et l'affiche.

const TAURI = window.__TAURI__;
const invoke = (cmd, args) => (TAURI ? TAURI.core.invoke(cmd, args) : Promise.reject("hors application"));

const $ = (id) => document.getElementById(id);
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const pct = (x) => Math.round(x * 100);

// Le serveur résout le combat instantanément alors que l'animation dure ~30 s en jeu :
// on garde le combat affiché un moment avant de passer à la prévision suivante.
const COMBAT_DISPLAY_MS = 35000;
const PHASE = { shop: "Recrutement", combat: "Combat", over: "Partie terminée", idle: "" };
const KW = [["divine_shield", "Bouclier"], ["poisonous", "Toxique"], ["venomous", "Venimeux"], ["reborn", "Réinc."], ["stealth", "Camouflé"]];
const RES = { win: "V", tie: "É", loss: "D" };
const RES_LABEL = { win: "victoire", tie: "égalité", loss: "défaite" };

function renderSim(prefix, a, emptyText) {
  const sim = a && a.data && a.data.sim;
  $(prefix).classList.toggle("empty", !sim);
  $(prefix + "-title").textContent = a ? a.title : emptyText;
  $(prefix + "-sub").innerHTML = !sim ? "" : a.data.estimate
    ? `<span class="estimate">Estimation</span> contre son dernier board connu, ${sim.runs.toLocaleString("fr-FR")} combats simulés.`
    : `${sim.runs.toLocaleString("fr-FR")} combats simulés en ${(sim.micros / 1000).toFixed(1)} ms.`;
  $(prefix + "-scale").hidden = !sim;
  if (sim) {
    $(prefix + "-scale").setAttribute("aria-label", `Victoire ${pct(sim.win)} %, égalité ${pct(sim.tie)} %, défaite ${pct(sim.loss)} %`);
    for (const [c, x] of [["w", sim.win], ["t", sim.tie], ["l", sim.loss]]) {
      const el = $(prefix + "-scale").querySelector("." + c);
      el.style.flex = `${x} 1 0`;
      el.querySelector("span").textContent = x >= 0.08 ? `${pct(x)} %` : "";
    }
  }
  $(prefix + "-text").textContent = a ? a.text : "";
  $(prefix + "-text").className = "verdict-text" + (a && a.level === "danger" ? " danger" : "");
}

let last = null;

function minion(m, extra = "") {
  const cls = ["minion", m.golden && "golden", m.taunt && "taunt", m.divine_shield && "shield"].filter(Boolean).join(" ");
  const tags = KW.filter(([k]) => m[k]).map(([, l]) => `<span>${l}</span>`);
  if (m.windfury > 1) tags.push(`<span>${m.windfury === 4 ? "Méga-furie" : "Furie"}</span>`);
  if ((m.special || []).includes("DEATHRATTLE")) tags.push(`<span class="warn">Râle</span>`);
  return `<div class="slot" title="${esc(m.name)}">
    <div class="${cls}" style="background-image:url('${esc(m.art)}')">
      <span class="tier">${m.tier}</span>
      <div class="tags">${tags.join("")}</div>
      <span class="stat atk">${m.atk}</span><span class="stat hp">${m.hp}</span>
    </div>
    <div class="minion-name">${esc(m.name)}</div>${extra}</div>`;
}
const board = (list, empty) => (list && list.length ? list.map(minion).join("") : `<span class="empty">${empty}</span>`);

function render(p) {
  last = p;
  $("status").textContent = p.status || "";
  $("status").title = p.status || "";
  const s = p.state;
  const playing = !!s;
  $("idle").hidden = playing;
  $("leaderboard").hidden = !playing;
  $("game").hidden = !playing;
  if (!playing) {
    $("facts").innerHTML = "";
    if (p.mode === "unsupported") {
      $("idle-title").textContent = "Mode pas encore pris en charge";
      $("idle-text").textContent = "Pour l'instant, l'analyseur ne suit que Battlegrounds. Les autres modes arriveront dans de prochaines mises à jour.";
    } else {
      $("idle-title").textContent = "Aucune partie en cours";
      $("idle-text").textContent = "Lance une partie de Battlegrounds : l'analyse démarre dès le choix du héros.";
    }
    return;
  }

  const turnLabel = s.phase === "over" ? `Place finale <b>${s.place ?? "?"}</b>` : `Tour <b>${s.turn}</b>`;
  $("facts").innerHTML = `<span>${PHASE[s.phase] || ""}</span><span>${turnLabel}</span>
    <span>Taverne <b>${s.tier || "–"}</b></span><span><b>${s.gold}</b> or</span>`;

  const nextId = s.next_opponent && s.next_opponent.player_id;
  const myId = s.me && s.me.player_id;
  $("heroes").innerHTML = (s.leaderboard || []).map((h) => {
    const tag = h.player_id === myId ? " · toi" : h.player_id === nextId ? " · prochain" : "";
    return `<li class="hero ${h.player_id === nextId ? "next" : ""} ${h.player_id === myId ? "me" : ""} ${h.dead ? "dead" : ""}">
      <span class="place">${h.place || ""}</span>
      <img src="${esc(h.art)}" alt="">
      <span class="name">${esc(h.name)}<small>Taverne ${h.tier}${tag}</small></span>
      <span class="hp">${h.hp}</span></li>`;
  }).join("");

  const adv = p.advice || [];
  const find = (k) => adv.find((a) => a.plugin === "combat_sim" && a.key === k);
  const fight = find("combat");
  const preview = find("preview");
  const fresh = fight && Date.now() - fight.ts < COMBAT_DISPLAY_MS;

  // Panneau gauche : combat en cours / dernier combat (prédiction puis résultat réel)
  $("last-label").textContent = fresh ? "Combat en cours" : "Dernier combat";
  renderSim("last", fight, "Pas encore de combat dans cette partie.");
  const res = fight && fight.data.result;
  // Le résultat est connu tout de suite dans le journal : on attend la fin de l'animation pour ne rien gâcher.
  $("last-result").textContent = !res ? "" : fresh ? "Résultat après l'animation…" :
    `Résultat : ${RES_LABEL[res]}${fight.data.damage ? ` (${fight.data.damage} dégâts)` : ""}`;
  $("last-result").className = "result " + (res && !fresh ? res : "");

  // Panneau droit : prochain combat (estimation contre le dernier board connu)
  renderSim("next", preview, s.next_opponent ? `Prochain adversaire : ${s.next_opponent.name}.` : "Prochain adversaire pas encore connu.");

  // Boards : ceux du combat affiché, sinon board actuel + dernier board connu de l'adversaire
  let opp = null;
  let mine = s.board;
  let oppTitle = "Board adverse";
  if (fresh && fight.data.opp_board) {
    opp = fight.data.opp_board;
    mine = fight.data.my_board;
    oppTitle = `Board de ${fight.title.replace(/^Combat contre /, "")} (combat du tour ${fight.data.turn})`;
  } else if (s.next_opponent_board) {
    opp = s.next_opponent_board.board;
    const ago = s.turn - s.next_opponent_board.turn;
    const when = ago <= 0 ? "ce tour" : `il y a ${ago} tour${ago > 1 ? "s" : ""}`;
    oppTitle = `Dernier board connu de ${s.next_opponent ? s.next_opponent.name : "l'adversaire"} (${when})`;
  } else if (s.next_opponent) {
    oppTitle = `${s.next_opponent.name} : board encore inconnu`;
  }
  $("opp-title").textContent = oppTitle;
  $("opp-board").innerHTML = board(opp, "Visible après votre premier affrontement.");
  $("my-board").innerHTML = board(mine, "Aucun serviteur sur le board.");

  const shown = (s.history || []).slice(0, fresh && res ? -1 : undefined);
  $("history").innerHTML = shown
    .map((h) => `<span class="chip ${h.result}" title="Tour ${h.turn}">${RES[h.result]}${h.damage ? " " + h.damage : ""}</span>`)
    .join("") || `<span class="empty hint">Aucun combat pour l'instant.</span>`;

  renderTavern(s, adv);

  // Conseils des autres plugins (futurs compris)
  $("notes").innerHTML = adv
    .filter((a) => !(a.plugin === "combat_sim" && (a.key === "combat" || a.key === "preview")))
    .filter((a) => a.plugin !== "tavern")
    .filter((a) => !(fresh && a.key === "accuracy")) // pas de résultat avant la fin de l'animation
    .map((a) => `<div class="note ${esc(a.level)}"><h3>${esc(a.title)}</h3><p>${esc(a.text)}</p></div>`)
    .join("");
}

// --- Taverne : offres classées, plan du tour, probabilités ------------------------
const RACE = { BEAST: "Bêtes", DEMON: "Démons", DRAGON: "Dragons", ELEMENTAL: "Élémentaires", MECHANICAL: "Méca",
  MURLOC: "Murlocs", NAGA: "Nagas", PIRATE: "Pirates", QUILBOAR: "Huran", UNDEAD: "Morts-vivants", ABERRATION: "Aberrations" };
const STEP = { sell: "Vendre", upgrade: "Monter au", buy: "Acheter", play: "Jouer" };
const signed = (x) => (x > 0 ? "+" : x < 0 ? "−" : "±") + Math.abs(pct(x)) + " %";

function offerBadge(o) {
  if (!o) return "";
  const parts = [];
  if (o.in_best) parts.push(`<span class="pick">Conseillé</span>`);
  if (o.triple) parts.push(`<span class="pick">Triple</span>`);
  else if (o.pair) parts.push(`<span class="soft">Paire</span>`);
  if (Math.abs(o.win_delta) >= 0.01) parts.push(`<span class="${o.win_delta > 0 ? "up" : "down"}" title="Victoire si tu l'achètes seul">${signed(o.win_delta)}</span>`);
  return `<div class="badges">${parts.join("")}</div>`;
}

function renderTavern(s, adv) {
  const tav = s.phase === "shop" ? s.tavern : null;
  $("tavern").hidden = !tav;
  if (!tav) return;
  const plan = adv.find((a) => a.plugin === "tavern" && a.key === "plan");
  const odds = adv.find((a) => a.plugin === "tavern" && a.key === "odds");
  const rec = plan && plan.data.rec.turn === s.turn ? plan.data.rec : null;
  const pending = !rec || (odds && odds.ts > plan.ts);

  const meta = [tav.upgrade_cost > 0 ? `niveau suivant ${tav.upgrade_cost} or` : "niveau maximum", `relance ${tav.reroll_cost} or`];
  if (tav.frozen) meta.push("gelée");
  $("tavern-meta").textContent = "· " + meta.join(" · ");
  // L'ordre de la taverne est celui du jeu : on ne trie pas, on annote.
  $("offers").innerHTML = tav.offers.length
    ? tav.offers.map((m, i) => {
        const o = rec && rec.offers.find((x) => x.index === i && x.card_id === m.card_id);
        return minion(m, offerBadge(o));
      }).join("")
    : `<span class="empty">Taverne vide.</span>`;

  const items = [];
  const d = odds && odds.data;
  for (const r of (d && d.pairs) || []) {
    items.push(`<li><b>Triple ${esc(r.name)}</b> ${pct(r.p_refresh)} % par relance${r.p_turn > 0 ? `, ${pct(r.p_turn)} % avec ton or` : ""}</li>`);
  }
  for (const r of (d && d.races) || []) {
    items.push(`<li><b>${RACE[r.race] || r.race}</b> ${pct(r.p_refresh)} % d'en voir au moins un, ${r.expected.toFixed(1).replace(".", ",")} en moyenne par taverne</li>`);
  }
  if (d && d.lobby && d.lobby.length) items.push(`<li class="hint">Types vus : ${d.lobby.map((r) => RACE[r] || r).join(", ")}</li>`);
  $("odds").innerHTML = items.join("");

  $("plan-title").textContent = pending ? "Plan conseillé · calcul…" : "Plan conseillé";
  if (!rec) {
    $("plan-steps").innerHTML = "";
    $("plan-sub").textContent = "Le plan arrive dans un instant.";
    return;
  }
  const b = rec.best;
  $("plan-steps").innerHTML = b.steps.length
    ? b.steps.map((st) => `<li><b>${STEP[st.kind] || ""}</b> ${esc(st.kind === "upgrade" ? st.name.toLowerCase() : st.name)}</li>`).join("")
    : `<li><b>Garder</b> ton board tel quel</li>`;
  const vs = rec.synthetic ? "des boards types du tour (adversaires encore inconnus)" : rec.opponents.join(", ");
  let sub = `Victoire estimée ${pct(b.win)} %`;
  if (b.steps.length) sub += ` (${pct(rec.baseline.win)} % sans rien faire)`;
  if (b.lethal >= 0.01) sub += `, risque de mort ${pct(b.lethal)} %`;
  sub += `. Contre ${vs} · ${rec.combats.toLocaleString("fr-FR")} combats en ${Math.round(rec.micros / 1000)} ms.`;
  $("plan-sub").textContent = sub;
}

// --- Réglages -----------------------------------------------------------------
$("settings-btn").addEventListener("click", () => {
  const open = $("settings").hidden;
  $("settings").hidden = !open;
  $("settings-btn").setAttribute("aria-expanded", String(open));
});
$("hs-dir-save").addEventListener("click", async () => {
  try {
    const found = await invoke("set_hearthstone_dir", { dir: $("hs-dir").value });
    $("hs-dir-result").textContent = !$("hs-dir").value.trim()
      ? "Détection automatique rétablie."
      : found ? "Dossier enregistré : Hearthstone trouvé." : "Dossier enregistré, mais aucun dossier Logs ni Hearthstone.exe dedans. Vérifie le chemin.";
  } catch (e) {
    $("hs-dir-result").textContent = `Enregistrement impossible : ${e}`;
  }
});

// --- Mises à jour -------------------------------------------------------------
async function checkUpdate() {
  try {
    const u = await invoke("check_update");
    if (!u) return;
    $("update-text").textContent = `Nouvelle version ${u.version} disponible.`;
    $("update").hidden = false;
  } catch (e) {
    console.warn("Vérification des mises à jour impossible :", e);
  }
}
$("update-btn").addEventListener("click", async () => {
  $("update-btn").disabled = true;
  $("update-text").textContent = "Téléchargement de la mise à jour…";
  try {
    await invoke("install_update");
  } catch (e) {
    $("update-text").textContent = `Mise à jour impossible : ${e}`;
    $("update-btn").disabled = false;
  }
});

// --- Démarrage ----------------------------------------------------------------
async function start() {
  if (!TAURI) {
    if (window.MOCK_PAYLOAD) render(window.MOCK_PAYLOAD);
    return;
  }
  await TAURI.event.listen("payload", (e) => render(e.payload));
  render(await invoke("get_payload"));
  invoke("get_settings").then((s) => { $("hs-dir").value = s.hearthstone_dir || ""; });
  invoke("app_version").then((v) => { $("version").textContent = v; });
  checkUpdate();
  setInterval(checkUpdate, 6 * 3600 * 1000);
}
// Repasse du combat à la prévision quand la fenêtre d'affichage expire
setInterval(() => last && render(last), 2000);
start();
