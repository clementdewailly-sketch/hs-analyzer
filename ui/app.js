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

function minion(m) {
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
    <div class="minion-name">${esc(m.name)}</div></div>`;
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

  // Conseils des autres plugins (futurs compris)
  $("notes").innerHTML = adv
    .filter((a) => !(a.plugin === "combat_sim" && (a.key === "combat" || a.key === "preview")))
    .filter((a) => !(fresh && a.key === "accuracy")) // pas de résultat avant la fin de l'animation
    .map((a) => `<div class="note ${esc(a.level)}"><h3>${esc(a.title)}</h3><p>${esc(a.text)}</p></div>`)
    .join("");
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
