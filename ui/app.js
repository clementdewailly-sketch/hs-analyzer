"use strict";
// Interface : reçoit l'état du moteur (événement « payload ») et l'affiche.

const TAURI = window.__TAURI__;
const invoke = (cmd, args) => (TAURI ? TAURI.core.invoke(cmd, args) : Promise.reject("hors application"));

const $ = (id) => document.getElementById(id);
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const pct = (x) => Math.round((x || 0) * 100);
const dec = (x) => (x || 0).toFixed(1).replace(".", ",");
const icon = (id, cls = "") => `<svg class="${cls}" aria-hidden="true"><use href="#${id}"/></svg>`;
const fr = (x, d = 1) => x.toFixed(d).replace(".", ",");
const num = (n) => n.toLocaleString("fr-FR");

/** Ne réécrit un élément que si son contenu change (pas de clignotement, images gardées). */
function setHTML(el, html) {
  if (el._html !== html) {
    el._html = html;
    el.innerHTML = html;
  }
}
function show(el, on) {
  el.hidden = !on;
}

const PHASE = { shop: "Recrutement", combat: "Combat", over: "Partie terminée" };
const RES_LABEL = { win: "Victoire", tie: "Égalité", loss: "Défaite" };
const RES_SHORT = { win: "V", tie: "É", loss: "D" };
const RACE = {
  BEAST: "Bêtes", DEMON: "Démons", DRAGON: "Dragons", ELEMENTAL: "Élémentaires", MECHANICAL: "Méca", MURLOC: "Murlocs",
  NAGA: "Nagas", PIRATE: "Pirates", QUILBOAR: "Huran", UNDEAD: "Morts-vivants", ABERRATION: "Aberrations",
};
const ordinal = (n) => (n === 1 ? "1re" : `${n}e`);

// --- Composants ------------------------------------------------------------------

function minion(m, { badge = "", cls = "" } = {}) {
  const kinds = [m.golden && "golden", m.taunt && "taunt", m.divine_shield && "shield", m.reborn && "reborn", m.stealth && "stealth"];
  const marks = [];
  if ((m.special || []).includes("DEATHRATTLE")) marks.push(icon("i-skull", "dr"));
  if (m.poisonous || m.venomous) marks.push(icon("i-drop", "venom"));
  if (m.windfury > 1) marks.push(icon("i-wind", "wind"));
  const kw = [m.taunt && "Provocation", m.divine_shield && "Bouclier divin", m.reborn && "Réincarnation", m.poisonous && "Toxicité",
    m.venomous && "Venimeux", m.windfury === 2 && "Furie des vents", m.windfury === 4 && "Méga-furie des vents", m.stealth && "Camouflage",
    (m.special || []).includes("DEATHRATTLE") && "Râle d'agonie"].filter(Boolean);
  const title = `${m.name}${m.golden ? " (doré)" : ""}, ${m.atk}/${m.hp}, niveau ${m.tier}${kw.length ? `. ${kw.join(", ")}` : ""}`;
  const tier = Math.max(1, Math.min(7, m.tier || 1));
  return `<div class="slot ${cls}" title="${esc(title)}">
    <div class="token ${kinds.filter(Boolean).join(" ")}">
      <div class="face" style="background-image:url('${esc(m.art)}')"></div>
      <div class="tiers">${icon("i-star").repeat(tier)}</div>
      <span class="gem atk">${icon("i-gem")}<b${m.atk >= 100 ? ' class="wide"' : ""}>${m.atk}</b></span>
      <span class="gem hp">${icon("i-drop")}<b${m.hp >= 100 ? ' class="wide"' : ""}>${m.hp}</b></span>
      <div class="marks">${marks.join("")}</div>
    </div>
    <div class="name">${esc(m.name)}</div>${badge}</div>`;
}
/** Texte de carte venu du moteur : tout est échappé, seules <b> et <i> reviennent. */
const richText = (t) => esc(t).replace(/&lt;(\/?)([bi])&gt;/g, "<$1$2>");
const plain = (t) => String(t || "").replace(/<\/?[bi]>/g, "");

/** Mots-clés lisibles d'un serviteur (pour le détail au survol). */
function keywords(m) {
  return [m.taunt && "Provocation", m.divine_shield && "Bouclier divin", m.reborn && "Réincarnation", m.venomous && "Venimosité",
    m.windfury > 1 && "Furie des vents", m.stealth && "Camouflage", m.resilient && "Résilience", m.rally && "Ralliement",
    (m.special || []).includes("DEATHRATTLE") && "Râle d'agonie"].filter(Boolean);
}

/** Détail d'une carte, affiché au survol (ou au focus clavier) : texte, types, mots-clés. */
function tip(name, meta, text, extra = "") {
  return `<div class="tip" role="tooltip"><b>${esc(name)}</b><small>${esc(meta)}</small>${text ? `<p>${richText(text)}</p>` : ""}${extra}</div>`;
}

/** Carte du tour, compacte : portrait, nom, stats, mots-clés en icônes. Le texte vient au survol. */
function card(m, { badge = "", cls = "", use = null } = {}) {
  const art = [m.taunt && "taunt", m.divine_shield && "shield", m.reborn && "reborn", m.stealth && "stealth", m.resilient && "resilient"].filter(Boolean).join(" ");
  const marks = [];
  if ((m.special || []).includes("DEATHRATTLE")) marks.push(icon("i-skull", "dr"));
  if (m.poisonous || m.venomous) marks.push(icon("i-drop", "venom"));
  if (m.windfury > 1) marks.push(icon("i-wind", "wind"));
  const tier = Math.max(1, Math.min(7, m.tier || 1));
  const races = (m.races || []).filter((r) => r !== "INVALID").map((r) => (r === "ALL" ? "Tous" : RACE1[r] || r)).join(", ");
  const meta = [`Niveau ${m.tier}`, races, `${m.atk}/${m.hp}`, ...keywords(m)].filter(Boolean).join(" · ");
  const useTag = use == null ? "" : `<span class="use" title="Part de la force du board qu'elle porte (synergies)">${pct(use)} %</span>`;
  return `<article class="mc ${m.golden ? "golden " : ""}${cls}" tabindex="0" aria-label="${esc(`${m.name}${m.golden ? " (doré)" : ""}, ${m.atk}/${m.hp}`)}">
    <div class="frame">
      <div class="art ${art}"><div class="face" style="background-image:url('${esc(m.art)}')"></div>
        <div class="tiers">${icon("i-star").repeat(tier)}</div><div class="marks">${marks.join("")}</div></div>
      <h3 class="nm">${esc(m.name)}</h3>
      <span class="gem atk">${icon("i-gem")}<b${m.atk >= 100 ? ' class="wide"' : ""}>${m.atk}</b></span>
      <span class="gem hp">${icon("i-drop")}<b${m.hp >= 100 ? ' class="wide"' : ""}>${m.hp}</b></span>
      ${useTag}
    </div>${tip(`${m.name}${m.golden ? " (doré)" : ""}`, meta, m.text)}${badge}</article>`;
}

/** Sort de la taverne : illustration, coût, texte. */
function spellCard(sp, picked, { unit = "pièce", cls = "" } = {}) {
  const cost = `${sp.cost} ${unit}${sp.cost > 1 ? "s" : ""}`;
  return `<article class="mc spell${picked ? " picked" : ""} ${cls}" tabindex="0" aria-label="${esc(`${sp.name}, ${cost}`)}">
    <div class="frame">
      <div class="art"><div class="face" style="background-image:url('${esc(sp.art)}')"></div></div>
      <h3 class="nm">${esc(sp.name)}</h3>
      <span class="gem cost">${icon(unit === "Chronum" ? "i-gem" : "i-coin")}<b>${sp.cost}</b></span>
    </div>${tip(sp.name, cost, sp.text)}<div class="badges">${picked ? `<span class="pick">Conseillé</span>` : ""}</div></article>`;
}
const cards = (list, empty, opts) => (list && list.length ? list.map((m) => card(m, opts && opts(m))).join("") : `<span class="empty">${empty}</span>`);
const RACE1 = {
  BEAST: "Bête", DEMON: "Démon", DRAGON: "Dragon", ELEMENTAL: "Élémentaire", MECHANICAL: "Méca", MURLOC: "Murloc",
  NAGA: "Naga", PIRATE: "Pirate", QUILBOAR: "Huran", UNDEAD: "Mort-vivant", ABERRATION: "Aberration",
};

const board = (list, empty, opts) => (list && list.length ? list.map((m) => minion(m, opts && opts(m))).join("") : `<span class="empty">${empty}</span>`);

function scale(el, sim) {
  if (!sim) {
    setHTML(el, "");
    return;
  }
  el.setAttribute("aria-label", `Victoire ${pct(sim.win)} %, égalité ${pct(sim.tie)} %, défaite ${pct(sim.loss)} %`);
  setHTML(el, [["w", sim.win], ["t", sim.tie], ["l", sim.loss]]
    .map(([c, x]) => `<div class="${c}" style="flex:${x} 1 0"><span>${x >= 0.13 ? `${pct(x)} %` : ""}</span></div>`).join(""));
}

const pill = (inner, cls = "", title = "") => `<span class="pill ${cls}"${title ? ` title="${esc(title)}"` : ""}>${inner}</span>`;
const power = (p) => p && pill(`<i style="background-image:url('${esc(p.art)}')"></i>${esc(p.name)}`, "power", p.name);

// --- Rendu -------------------------------------------------------------------------

let last = null;

function render(p) {
  last = p;
  const status = p.status || "";
  const live = status.startsWith("En direct");
  $("live").classList.toggle("on", live);
  $("status").textContent = live ? "En direct" : status;
  $("live").title = status;

  const s = p.state;
  show($("idle"), !s);
  renderAi(p.ai);
  for (const id of ["lobby", "stage", "side"]) show($(id), !!s);
  if (!s) {
    setHTML($("facts"), "");
    const other = p.mode === "unsupported";
    $("idle-title").textContent = other ? "Ce mode n'est pas encore suivi" : "La taverne est calme";
    $("idle-text").textContent = other
      ? "Pour l'instant, l'analyseur ne suit que Battlegrounds. Les autres modes arriveront dans de prochaines mises à jour."
      : "Lance une partie de Battlegrounds : l'analyse démarre dès le choix du héros.";
    return;
  }

  const adv = p.advice || [];
  const find = (plugin, key) => adv.find((a) => a.plugin === plugin && a.key === key);
  const fight = find("combat_sim", "combat");
  // Le combat du tour en cours : son résultat est déjà dans le journal mais on attend la
  // fin de l'animation (le tour suivant) pour ne rien gâcher.
  const fighting = s.phase === "combat" && fight && fight.data.turn === s.turn;

  renderFacts(s, find);
  renderBartender(s);
  renderLobby(s, find("tavern", "lobby"));
  renderStage(s, adv, fight, fighting);
  $("side").dataset.phase = s.phase;
  renderHeroes(s, find("ai", "heroes"));
  renderPlan(s, adv);
  renderSynergy(s, find("tavern", "synergy"));
  bobComment(s, adv);
  renderFight(s, fight, fighting);
  renderNext(s, find("combat_sim", "preview"));
  renderOdds(s, find("tavern", "odds"));
  renderEnd(s, find("tavern", "debrief"));
  renderHistory(s, find("combat_sim", "accuracy"), fighting);

  // Conseils des futurs plugins
  setHTML($("notes"), adv
    .filter((a) => !["tavern", "combat_sim", "ai"].includes(a.plugin))
    .map((a) => `<div class="note ${esc(a.level)}"><h3>${esc(a.title)}</h3><p>${esc(a.text)}</p></div>`).join(""));
}

function renderFacts(s, find) {
  const picking = !!s.hero_choice;
  const turn = s.phase === "over" || picking ? "" : `<span class="fact">Tour <b>${s.turn}</b></span>`;
  setHTML($("facts"), `<span class="phase">${picking ? "Choix du héros" : PHASE[s.phase] || ""}</span>${turn}
    <span class="fact" title="Niveau de taverne">${icon("i-star", "star")}<b>${s.tier || "–"}</b></span>
    <span class="fact" title="Pièces d'or">${icon("i-coin", "coin")}<b>${s.gold}</b></span>
    ${forecastFact(s, find)}
    ${altFact(s)}
    ${deityFact(s.deity)}
    ${s.duo ? `<span class="phase duo" title="Les conseils sont calculés comme en solo pour l'instant">Mode Duo, conseils approximatifs</span>` : ""}`);
}

// Taverne distordue (saison 15) : 2 Chronum à dépenser aux tours 6 et 9
function altFact(s) {
  if (s.phase === "over") return "";
  if (s.alt_tavern) return `<span class="fact warp" title="Tu as 2 Chronum : une carte à 2, ou deux cartes à 1">${icon("i-gem")}Taverne distordue</span>`;
  if (s.alt_tavern_in == null) return "";
  const n = s.alt_tavern_in;
  const when = n <= 0 ? "ce tour" : n === 1 ? "au prochain tour" : `dans <b>${n}</b> tours`;
  return `<span class="fact warp" title="La taverne distordue ouvre au début du tour : 2 Chronum pour des cartes chronodistordues (niveau 3 au tour 6, niveau 5 au tour 9)">${icon("i-gem")}Taverne distordue ${when}</span>`;
}

const DEITY_ART = { BGFYM_000: "C'Thun", BGFYM_009: "N'Zoth", BGFYM_011: "Y'Shaarj" };
function deityName(d) {
  return DEITY_ART[d.card_id.slice(0, 9)] || "Divinité";
}
// Ta Divinité : se réveille en combat après 4 Aberrations alliées mortes
function deityFact(d) {
  if (!d) return "";
  const art = `https://art.hearthstonejson.com/v1/256x/${d.card_id}.jpg`;
  return `<span class="fact deity" title="Ta Divinité : elle se réveille en combat une fois que 4 Aberrations alliées sont mortes."><i style="background-image:url('${art}')"></i>${esc(deityName(d))} <b>${d.atk}/${d.hp}</b></span>`;
}

// Place prévue par le labo pour le board du dernier combat
function forecastFact(s, find) {
  const f = find("lab", "forecast");
  if (!f || s.phase === "over" || f.data.turn < s.turn - 1) return "";
  const d = f.data;
  const top = d.duo ? "top 2" : "top 4";
  const who = d.duo ? "les équipes dans votre situation" : "les joueurs dans ta situation";
  const tip = `Au labo, ${who} (tour ${d.turn}, board plus fort que ${Math.round(d.strength * 100)} % des boards typiques, mêmes PV) finissent en moyenne ${dec(d.place)}e${d.duo ? " sur 4" : ""}, ${top} dans ${Math.round(d.top4 * 100)} % des cas. ${d.n} cas comparables sur ${d.games} parties simulées.`;
  return `<span class="fact forecast" title="${esc(tip)}">Place prévue <b>${dec(d.place)}${d.duo ? "/4" : ""}</b><small>${top} : ${Math.round(d.top4 * 100)} %</small></span>`;
}

// Le portrait du tavernier choisi dans le jeu (Bob ou un de ses costumes).
function renderBartender(s) {
  const art = s.bartender || "";
  document.querySelectorAll(".bob-face").forEach((el) => {
    if (el.dataset.art === art) return;
    el.dataset.art = art;
    el.style.backgroundImage = art ? `url('${art}')` : "";
    el.classList.toggle("has-art", !!art);
  });
}

const SCEN = { prudent: "Peu avancé", "médian": "Progression normale", fort: "Très avancé" };
const streakText = (n) => n >= 2 ? `${n} combats sans défaite` : n <= -2 ? `${-n} défaites d'affilée` : "";

function renderLobby(s, lobby) {
  const nextId = s.phase !== "over" && s.next_opponent && s.next_opponent.player_id;
  const myId = s.me && s.me.player_id;
  const intel = {};
  for (const p of (lobby && lobby.data.turn === s.turn && lobby.data.players) || []) intel[p.player_id] = p;
  setHTML($("heroes"), (s.leaderboard || []).map((h) => {
    const me = h.player_id === myId;
    const next = h.player_id === nextId;
    const p = intel[h.player_id];
    const races = p ? p.races.map((r) => RACE[r] || r).join(", ") : "";
    const med = p && p.scenarios.find((x) => x.label === "médian" || x.label === "vu");
    const facts = [races, med ? `≈ ${med.stats} stats` : ""].filter(Boolean).join(" · ");
    const sub = me ? `<small class="tag">Toi</small>` : next ? `<small class="tag">Prochain adversaire</small>` : h.dead ? `<small>Éliminé</small>`
      : `<small>Taverne ${h.tier}${facts ? ` · ${esc(facts)}` : ""}</small>`;
    const tip = p ? [
      `Taverne ${h.tier}`, h.triples ? `${h.triples} triple${h.triples > 1 ? "s" : ""}` : "", streakText(h.streak),
      races ? `Joue ${races}` : "",
      p.seen_turn != null ? `Board vu au tour ${p.seen_turn} : ${p.seen_size} serviteurs, ${p.seen_stats} stats` : "Board jamais vu",
      p.scenarios.length === 3 ? `Estimé aujourd'hui : ${p.scenarios.map((x) => x.stats).join(" / ")} stats (peu avancé / normal / fort)` : "",
    ].filter(Boolean).join("\n") : "";
    const streak = !me && !h.dead && Math.abs(h.streak) >= 2
      ? `<span class="streak ${h.streak > 0 ? "up" : "down"}" title="${streakText(h.streak)}">${h.streak > 0 ? "+" : "−"}${Math.abs(h.streak)}</span>` : "";
    return `<li class="hero${me ? " me" : ""}${next ? " next" : ""}${h.dead ? " dead" : ""}"${tip ? ` title="${esc(tip)}"` : ""}>
      <span class="rank">${h.place || ""}</span>
      <span class="portrait" style="background-image:url('${esc(h.art)}')"><span class="lvl" title="Taverne ${h.tier}">${h.tier}</span>${streak}</span>
      <span class="who"><b>${esc(h.name)}</b>${sub}</span>
      <span class="health" title="${h.hp} PV${h.armor ? ` dont ${h.armor} d'armure` : ""}">${icon("i-drop")}<b>${h.hp}</b></span></li>`;
  }).join(""));
}

function renderStage(s, adv, fight, fighting) {
  const shop = s.phase === "shop" && s.tavern;
  const showFight = fight && (fighting || s.phase === "over");
  let topTitle, top, topPills = "", mine = s.board, mineTitle = "Ton board", topCount = 7;
  const disc = s.discover && !s.discover.chosen && s.phase === "shop" ? s.discover : null;

  if (disc) {
    // Découverte en cours (taverne distordue, récompense de triple…) : ses cartes, et le conseil
    const da = adv.find((a) => a.plugin === "tavern" && a.key === "discover");
    const advice = da && da.data.advice.turn === s.turn && da.data.advice.source === disc.source ? da.data.advice : null;
    const best = advice && advice.ranked[0] ? advice.ranked[0].picks : [];
    const alt = disc.budget != null;
    topTitle = alt ? "Taverne distordue" : disc.source_name || "Découverte";
    topPills = alt ? pill(`${icon("i-gem")}<b>${disc.budget}</b> Chronum`, "warp", "Les Chronum non dépensés sont perdus") : advice ? "" : pill("calcul…");
    top = disc.options.map((id, i) => {
      const m = (disc.minions || [])[i];
      const picked = best.includes(i);
      const cost = (disc.costs || [])[i];
      if (m) {
        const badge = `<div class="badges">${picked ? `<span class="pick">Conseillé</span>` : ""}${cost != null ? `<span class="soft">${cost} Chronum</span>` : ""}</div>`;
        return card(m, { badge, cls: picked ? "picked" : "" });
      }
      const sp = { name: disc.names[i], cost: cost ?? 0, art: `https://art.hearthstonejson.com/v1/256x/${id}.jpg`, text: "" };
      return spellCard(sp, picked, { unit: alt ? "Chronum" : "pièce" });
    }).join("");
    topCount = disc.options.length;
  } else if (shop) {
    const tav = s.tavern;
    const planAdv = adv.find((a) => a.plugin === "tavern" && a.key === "plan");
    const rec = planAdv && planAdv.data.rec.turn === s.turn ? planAdv.data.rec : null;
    topTitle = "Taverne de Bob";
    topPills = [
      tav.upgrade_cost > 0 ? pill(`${icon("i-up", "star")}Niveau ${s.tier + 1} <b>${tav.upgrade_cost}</b>${icon("i-coin", "coin")}`, "", "Coût du niveau suivant")
        : s.tier >= 6 ? pill(`${icon("i-star", "star")}Niveau maximum`) : "",
      pill(`${icon("i-reroll")}Relance <b>${tav.reroll_cost}</b>${icon("i-coin", "coin")}`),
      tav.frozen ? pill(`${icon("i-snow")}Gelée`, "frost") : "",
    ].join("");
    // L'ordre est celui du jeu : on annote sans trier.
    const spells = tav.spell_offers || [];
    const spellPick = rec && rec.best.steps.find((st) => st.kind === "spell");
    const synAdv = adv.find((a) => a.plugin === "tavern" && a.key === "synergy");
    const synFits = (synAdv && synAdv.data.board && synAdv.data.board.turn === s.turn && synAdv.data.board.offers) || [];
    top = tav.offers.length
      ? tav.offers.map((m, i) => {
          const o = rec && rec.offers.find((x) => x.index === i && x.card_id === m.card_id);
          const fit = synFits.find((x) => x.index === i && x.card_id === m.card_id);
          return card(m, { badge: offerBadge(o, fit), cls: [tav.frozen && "frozen", o && o.in_best && "picked"].filter(Boolean).join(" ") });
        }).join("")
      : `<span class="empty">La taverne est vide.</span>`;
    if (spells.length) top += `<span class="divider" aria-hidden="true"></span>` + spells.map((sp) => spellCard(sp, spellPick && spellPick.card_id === sp.card_id)).join("");
    topCount = tav.offers.length + spells.length;
  } else if (showFight) {
    const name = fight.title.replace(/^Combat contre /, "");
    topTitle = `Board de ${name}`;
    top = cards(fight.data.opp_board, "Aucun serviteur.");
    mine = fight.data.my_board;
    mineTitle = s.phase === "over" ? `Ton board au dernier combat` : "Ton board";
  } else {
    const kb = s.next_opponent_board;
    topTitle = s.next_opponent ? `Board de ${s.next_opponent.name}` : "Board adverse";
    top = cards(kb && kb.board, "Visible au premier affrontement.");
  }

  $("top-title").textContent = topTitle;
  setHTML($("top-pills"), topPills);
  $("top-board").style.setProperty("--n", Math.max(7, topCount));
  setHTML($("top-board"), top);
  $("seam").classList.toggle("versus", !!showFight && !shop);
  $("mine-title").textContent = mineTitle;
  setHTML($("me-pills"), [power(s.hero_power), ...(s.trinkets || []).map(power)].filter(Boolean).join(""));
  // Part de la force du board portée par chaque carte (synergies), sur le board du tour
  const syn = adv.find((a) => a.plugin === "tavern" && a.key === "synergy");
  const shares = syn && shop && syn.data.board.turn === s.turn && syn.data.board.cards.length === (mine || []).length
    ? syn.data.board.cards.map((c) => c.share) : null;
  setHTML($("my-board"), mine && mine.length ? mine.map((m, i) => card(m, { use: shares ? shares[i] : null })).join("") : `<span class="empty">Aucun serviteur sur ton board.</span>`);
  const hand = shop ? s.hand || [] : [];
  show($("row-hand"), hand.length > 0);
  setHTML($("hand-board"), board(hand, ""));
}

function offerBadge(o, fit) {
  const parts = [];
  if (fit && fit.effect >= 0.03) {
    const with_ = fit.partner ? `, surtout avec ${fit.partner[0]}` : "";
    parts.push(`<span class="syn" title="Son effet apporterait ${pct(fit.effect)} points de victoire à ton board, à stats égales${esc(with_)}">Synergie</span>`);
  }
  if (!o) return `<div class="badges">${parts.join("")}</div>`;
  if (o.in_best) parts.push(`<span class="pick">Conseillé</span>`);
  if (o.comp) {
    const role = o.comp.startsWith("pièce") ? "Clé" : o.comp.startsWith("soutien") ? "Soutien" : "Bonus";
    parts.push(`<span class="comp" title="${esc(o.comp)}">${role}</span>`);
  }
  if (o.triple) parts.push(`<span class="soft">Triple</span>`);
  else if (o.pair) parts.push(`<span class="soft">Paire</span>`);
  if (Math.abs(o.win_delta) >= 0.01) {
    const v = pct(o.win_delta);
    parts.push(`<span class="${v > 0 ? "up" : "down"}" title="Victoire au prochain combat si tu l'achètes seul">${v > 0 ? "+" : "−"}${Math.abs(v)} %</span>`);
  }
  return `<div class="badges">${parts.join("")}</div>`;
}

const STEP = {
  sell: ["i-coin", "Vendre"],
  upgrade: ["i-up", "Monter au"],
  buy: ["i-coin", "Acheter"],
  play: ["i-card", "Jouer"],
  spell: ["i-coin", "Acheter le sort"],
  reroll: ["i-reroll", "Relancer"],
  freeze: ["i-snow", "Geler"],
};

function renderPlan(s, adv) {
  const on = s.phase === "shop" && !!s.tavern && !s.hero_choice && s.turn >= 1;
  show($("card-plan"), on);
  if (!on) return;
  const plan = adv.find((a) => a.plugin === "tavern" && a.key === "plan");
  const odds = adv.find((a) => a.plugin === "tavern" && a.key === "odds");
  const rec = plan && plan.data.rec.turn === s.turn ? plan.data.rec : null;
  const pending = !rec || (odds && odds.ts > plan.ts);
  setHTML($("plan-title"), `Plan du tour ${s.turn}${pending ? ` <span class="pending">calcul…</span>` : ""}`);
  if (!rec) {
    setHTML($("plan-steps"), "");
    setHTML($("plan-odds"), "");
    $("plan-sub").textContent = "Le plan arrive dans un instant.";
    return;
  }
  const b = rec.best;
  setHTML($("plan-steps"), b.steps.length
    ? b.steps.map((st) => {
        const [ic, verb] = STEP[st.kind] || ["i-card", ""];
        const what = st.kind === "upgrade" ? st.name.toLowerCase() : /^(reroll|freeze)$/.test(st.kind) ? `la taverne <small>(${esc(st.name)})</small>` : esc(st.name);
        const gold = st.kind === "sell" ? " <span>+1</span>" : st.kind === "buy" ? " <span>−3</span>" : "";
        return `<li class="${st.kind}">${icon(ic)}<div><b>${verb}</b> ${what}${gold}</div></li>`;
      }).join("")
    : `<li class="keep">${icon("i-card")}<div><b>Garder</b> ton board tel quel</div></li>`);
  const tone = b.win >= 0.6 ? "" : b.win >= 0.35 ? "mid" : "low";
  let side = "de victoire estimée au prochain combat";
  if (b.steps.length && pct(b.win) !== pct(rec.baseline.win)) side += `, contre ${pct(rec.baseline.win)} % sans rien faire`;
  setHTML($("plan-odds"), `<b class="big ${tone}">${pct(b.win)} %</b><span>${side}</span>`);
  let sub = rec.synthetic
    ? "Simulé contre des boards types de ce tour, tes adversaires étant encore inconnus"
    : `Simulé contre ${[...new Set(rec.opponents.map((n) => n.replace(/ \((prudent|médian|fort)\)$/, "")))].join(", ")}, boards projetés à aujourd'hui`;
  sub += ` (${num(rec.combats)} combats en ${Math.max(1, Math.round(rec.micros / 1000))} ms).`;
  if (b.lethal >= 0.01) sub = `Risque de mort ${pct(b.lethal)} %. ` + sub;
  if (b.synergies && b.synergies.length) sub = `Synergies : ${b.synergies.join(", ")}. ` + sub;
  $("plan-sub").textContent = sub;
  // Les compositions vers lesquelles va le board, et ce qui leur manque
  const dirs = (b.directions || []).filter((d) => d.progress > 0);
  setHTML($("plan-dir"), dirs.map((d, i) => {
    const miss = d.missing.slice(0, 3).map((m) => esc(m[0])).join(", ");
    return `<div class="dir${i ? " alt" : ""}" title="${esc(d.plan || "")}"><b>${i ? "Sinon" : "Vise"} ${esc(d.name)}</b><span class="bar"><i style="width:${Math.max(4, pct(d.progress))}%"></i></span><span class="miss">${miss ? `il manque ${miss}` : "complète"}</span></div>`;
  }).join(""));
}

// Synergies du board : ce que chaque carte porte, les duos et trios qui comptent
function renderSynergy(s, syn) {
  const b = syn && syn.data.board;
  const on = s.phase === "shop" && b && b.turn === s.turn && b.cards.length > 1;
  show($("card-syn"), !!on);
  if (!on) return;
  const sorted = [...b.cards].sort((x, y) => y.share - x.share);
  const bars = sorted.map((c) => `<li><span class="nm">${esc(c.name)}</span><span class="bar"><i style="width:${Math.max(2, pct(c.share))}%"></i></span><b>${pct(c.share)} %</b></li>`).join("");
  const combo = (x) => `<li class="${x.value >= 0 ? "up" : "down"}"><span>${esc(x.names.join(" + "))}</span><b>${x.value >= 0 ? "+" : "−"}${Math.abs(pct(x.value))} pts</b></li>`;
  const duos = b.pairs.slice(0, 4).map(combo).join("");
  const trios = (b.trios || []).slice(0, 2).map(combo).join("");
  setHTML($("syn-cards"), bars);
  setHTML($("syn-combos"), duos + trios);
  let sub = `Les textes de tes cartes valent ${pct(Math.max(0, b.effects))} points de victoire, dont ${pct(b.synergy)} % viennent de leurs effets combinés. Duos et trios : ce que leurs effets apportent ensemble, à stats égales.`;
  if (b.handicap && Math.abs(b.handicap - 1) > 0.05) sub += ` Adversaires ajustés (stats ×${b.handicap.toFixed(2).replace(".", ",")}) pour que le combat soit disputé.`;
  $("syn-sub").textContent = sub + ` ${num(b.combats)} combats.`;
}

function renderFight(s, fight, fighting) {
  show($("card-fight"), !!fight);
  if (!fight) return;
  $("fight-label").textContent = fighting ? "Combat en cours" : "Dernier combat";
  $("fight-title").textContent = fight.title;
  // Estimation corrigée par l'IA quand elle fait mieux que le simulateur seul
  const ai = fight.data.ai;
  scale($("fight-scale"), ai || fight.data.sim);
  $("fight-ai").textContent = ai ? `Corrigé par l'IA locale. Simulateur seul : victoire ${pct(fight.data.sim.win)} %, égalité ${pct(fight.data.sim.tie)} %, défaite ${pct(fight.data.sim.loss)} %.` : "";
  const res = fight.data.result;
  const el = $("fight-result");
  if (fighting || !res) {
    el.textContent = fighting ? "Résultat à la fin de l'animation." : "";
    el.className = "outcome wait";
  } else {
    el.textContent = `Résultat : ${RES_LABEL[res].toLowerCase()}${fight.data.damage ? `, ${fight.data.damage} dégâts` : ""}`;
    el.className = "outcome " + res;
  }
  renderDuoOrder(fight.data.duo);
  $("fight-text").textContent = fight.text;
  $("fight-text").className = "card-text" + (fight.level === "danger" ? " danger" : "");
}

function renderNext(s, preview) {
  const n = s.next_opponent;
  const on = s.phase === "shop" && !!n;
  show($("card-next"), on);
  if (!on) return;
  const kb = s.next_opponent_board;
  const ago = kb ? s.turn - kb.turn : 0;
  const seen = !kb ? "Board encore inconnu" : ago <= 0 ? "Board vu ce tour" : `Board vu il y a ${ago} tour${ago > 1 ? "s" : ""}`;
  setHTML($("next-hero"), `<i style="background-image:url('${esc(n.art)}')"></i><div><b>${esc(n.name)}</b><small>${n.hp} PV, taverne ${n.tier}. ${seen}.</small></div>`);
  const sim = preview && preview.data && preview.data.sim;
  scale($("next-scale"), sim);
  $("next-text").textContent = sim ? preview.text : "Sa force sera estimée dès qu'on aura vu son board.";
  setHTML($("next-board"), kb ? board(kb.board, "") : "");
  const sc = (sim && preview.data.scenarios) || [];
  setHTML($("next-scen"), sc.map((x) => `<li class="${x.label === "médian" ? "mid" : ""}"><small>${SCEN[x.label] || esc(x.label)}</small>
    <b>${pct(x.win)} %</b><span>${x.stats} stats</span></li>`).join(""));
}

function renderOdds(s, odds) {
  const d = s.phase === "shop" && odds && odds.data;
  const items = [];
  for (const r of (d && d.pairs) || []) {
    const rolls = r.p_turn > 0 ? `${pct(r.p_turn)} % en relançant avec tout ton or` : "Garde 3 pièces pour l'acheter";
    items.push(`<li><b>Triple ${esc(r.name)}</b><span class="p">${pct(r.p_refresh)} %</span>
      <span class="bar"><i style="width:${pct(r.p_refresh)}%"></i></span><small>Par taverne. ${rolls}.</small></li>`);
  }
  for (const r of (d && d.races) || []) {
    items.push(`<li><b>${RACE[r.race] || r.race}</b><span class="p">${pct(r.p_refresh)} %</span>
      <span class="bar"><i style="width:${pct(r.p_refresh)}%"></i></span>
      <small>D'en voir au moins un par taverne, ${fr(r.expected)} en moyenne. ${r.on_board} sur ton board.</small></li>`);
  }
  // Les trois plus utiles : la colonne doit tenir sur l'écran
  show($("card-odds"), items.length > 0);
  setHTML($("odds"), items.slice(0, 3).join(""));
}

function renderEnd(s, debrief) {
  const on = s.phase === "over";
  show($("card-end"), on);
  if (!on) return;
  // Débrief : tes choix comparés au plan conseillé, tour par tour
  const d = debrief && debrief.data;
  if (d && d.turns.length) {
    const rows = d.turns.map((t) => {
      const gap = t.plan_win - t.actual_win;
      const cls = gap >= 0.05 ? "worse" : gap <= -0.05 ? "better" : "same";
      return `<li class="${cls}"><b>Tour ${t.turn}</b><span>Conseil : ${esc(t.plan)} (${pct(t.plan_win)} %)</span><span>Ton board : ${pct(t.actual_win)} %</span></li>`;
    });
    setHTML($("end-debrief"), `<h3>Débrief</h3><p>${d.followed} tour${d.followed > 1 ? "s" : ""} sur ${d.total} au niveau du conseil (à 3 points près).</p><ol>${rows.join("")}</ol>`);
  } else {
    setHTML($("end-debrief"), "");
  }
  $("end-place").textContent = s.place ? `${ordinal(s.place)} place` : "Partie finie";
  const h = s.history || [];
  const count = (r) => h.filter((x) => x.result === r).length;
  $("end-text").textContent = `${h.length} combats : ${count("win")} victoires, ${count("tie")} égalités, ${count("loss")} défaites.`;
}

function renderHistory(s, accuracy, fighting) {
  const h = s.history || [];
  show($("card-history"), h.length > 0);
  setHTML($("history"), h.map((x) => `<span class="chip ${x.result}" title="Tour ${x.turn} : ${RES_LABEL[x.result].toLowerCase()}${x.damage ? `, ${x.damage} dégâts` : ""}">${RES_SHORT[x.result]}${x.damage ? `<small>${x.damage}</small>` : ""}</span>`).join(""));
  $("accuracy").textContent = accuracy && !fighting ? accuracy.text : "";
}

function renderDuoOrder(duo) {
  if (!duo) {
    setHTML($("fight-duo"), "");
    return;
  }
  const me = last && last.state && last.state.me ? last.state.me.player_id : -1;
  const team = (list) => list.map((f) => `<span>${f.player_id === me ? "Toi" : esc(f.hero ? f.hero.name : "?")} <small>(${f.board.length})</small></span>`).join(`<i>puis</i>`);
  setHTML($("fight-duo"), `<p><b>Ton équipe</b>${team(duo.mine)}</p><p><b>En face</b>${team(duo.theirs)}</p>`);
}

function renderHeroes(s, adv) {
  const hc = s.hero_choice;
  show($("card-heroes"), !!hc);
  if (!hc) return;
  const stats = (adv && adv.data.stats) || [];
  setHTML($("heroes-pick"), hc.options.map((o) => {
    const st = stats.find((x) => x.card_id === o.card_id);
    const rec = st && st.games > 0
      ? `<b>${fr(st.avg_place)}</b><small>place moyenne, ${st.games} partie${st.games > 1 ? "s" : ""}</small>`
      : `<small>Pas encore joué</small>`;
    return `<li><i style="background-image:url('${esc(o.art)}')"></i><span>${esc(o.name)}</span><span class="rec">${rec}</span></li>`;
  }).join(""));
}

const SEVERITY = { 1: "info", 2: "à surveiller", 3: "probable bug" };

function renderAi(ai) {
  if (!ai) {
    $("idle-ai").textContent = "";
    return;
  }
  const learned = `Appris de ${num(ai.combats)} combat${ai.combats > 1 ? "s" : ""} et ${ai.games} partie${ai.games > 1 ? "s" : ""}.`;
  const acc = ai.accuracy != null ? ` Le simulateur a vu juste dans ${pct(ai.accuracy)} % des combats.` : "";
  $("idle-ai").textContent = `Bob, ton IA locale : ${learned}${acc}`;
}

// --- Bob, l'assistant conversationnel (modèle local via Ollama) -----------------------
const bob = { status: null, log: [], current: null, comment: { turn: -1, id: null, text: "" }, pulling: false, questions: [] };

// Questions toutes prêtes : l'app y répond elle-même, avec ou sans Ollama.
async function bobQuestions() {
  if (bob.questions.length) return;
  try {
    bob.questions = await invoke("bob_questions");
  } catch {
    bob.questions = [];
  }
  renderBobLog();
}

async function bobQuick(id, question) {
  if (bob.current) return;
  bob.log.push({ role: "user", content: question });
  let content;
  try {
    content = await invoke("bob_quick", { id });
  } catch (e) {
    content = `Je n'arrive pas à répondre : ${e}`;
  }
  bob.log.push({ role: "bob", content });
  renderBobLog();
}

async function bobRefresh() {
  try {
    bob.status = await invoke("bob_status");
  } catch {
    bob.status = null;
  }
  renderBobSetup();
}

function renderBobSetup() {
  const st = bob.status;
  const box = $("bob-setup");
  const ready = st && st.running && st.ready;
  show(box, !ready);
  $("bob-form").classList.toggle("off", !ready);
  if (ready) return;
  if (!st || !st.running) {
    setHTML(box, `<p>Choisis une question ci-dessous, j'y réponds tout de suite. <b>Pour discuter librement</b>, il me faut Ollama (gratuit) : installe-le depuis <code>ollama.com</code>, puis clique sur Vérifier.</p>
      <button type="button" data-bob="check">Vérifier</button>`);
  } else if (bob.pulling) {
    setHTML(box, `<p>Je télécharge ma cervelle (${esc(st.model)})…</p><div class="bar"><i id="bob-pull-bar"></i></div><p class="hint" id="bob-pull-text"></p>`);
  } else {
    setHTML(box, `<p><b>Ollama est prêt.</b> Il me manque ma cervelle : le modèle ${esc(st.model)} (${st.model.startsWith("qwen3") ? "environ 5 Go" : "environ 14 Go"}).</p>
      <button type="button" data-bob="pull">Installer ${esc(st.model)}</button>`);
  }
}

function renderBobLog() {
  setHTML($("bob-log"), bob.log.map((m) => `<li class="from-${m.role}${m.pending ? " pending" : ""}${m.error ? " error" : ""}">${esc(m.content) || (m.pending ? "…" : "")}</li>`).join(""));
  $("bob-log").scrollTop = $("bob-log").scrollHeight;
  setHTML($("bob-chips"), bob.questions.map(([id, q]) => `<button type="button" class="chip-q" data-q="${esc(id)}">${esc(q)}</button>`).join(""));
}

async function bobAsk(question) {
  if (!question.trim() || bob.current) return;
  const history = bob.log.filter((m) => !m.error).map((m) => ({ role: m.role === "bob" ? "assistant" : "user", content: m.content }));
  bob.log.push({ role: "user", content: question });
  const answer = { role: "bob", content: "", pending: true };
  bob.log.push(answer);
  renderBobLog();
  try {
    bob.current = { id: await invoke("bob_ask", { question, history }), msg: answer };
  } catch (e) {
    Object.assign(answer, { content: `Je n'arrive pas à répondre : ${e}`, pending: false, error: true });
    renderBobLog();
  }
}

/** Le mot de Bob sur le plan du tour (une fois par tour, si Bob est prêt). */
async function bobComment(s, adv) {
  const el = $("plan-bob");
  const st = bob.status;
  if (s.turn !== bob.comment.turn) {
    bob.comment.text = "";
    show(el, false);
  }
  if ((st && !st.comments) || s.phase !== "shop" || bob.comment.turn === s.turn) return;
  const plan = adv.find((a) => a.plugin === "tavern" && a.key === "plan");
  const odds = adv.find((a) => a.plugin === "tavern" && a.key === "odds");
  if (!plan || plan.data.rec.turn !== s.turn || (odds && odds.ts > plan.ts)) return;
  bob.comment.turn = s.turn;
  // Sans Ollama : la réponse toute prête de l'app sur le plan du tour
  if (!st || !st.ready) {
    try {
      bob.comment.text = await invoke("bob_quick", { id: "plan" });
      $("plan-bob").textContent = bob.comment.text;
      show($("plan-bob"), true);
    } catch {
      /* pas de commentaire ce tour */
    }
    return;
  }
  try {
    bob.comment.id = await invoke("bob_ask", { question: "En une ou deux phrases, avec ton style, dis-moi quoi faire ce tour-ci en t'appuyant sur le plan conseillé.", history: [] });
  } catch {
    bob.comment.id = null;
  }
}

function onBob(p) {
  if (p.id === bob.comment.id) {
    if (p.error) return;
    bob.comment.text += p.delta;
    $("plan-bob").textContent = bob.comment.text.trim();
    show($("plan-bob"), !!bob.comment.text.trim());
    return;
  }
  if (!bob.current || p.id !== bob.current.id) return;
  const m = bob.current.msg;
  m.content += p.delta;
  if (p.error) Object.assign(m, { content: p.error, error: true });
  if (p.done) {
    m.pending = false;
    m.content = m.content.trim();
    bob.current = null;
  }
  renderBobLog();
}

function onBobPull(p) {
  const bar = $("bob-pull-bar");
  if (bar && p.total) bar.style.width = `${Math.round((p.completed || 0) / p.total * 100)}%`;
  const t = $("bob-pull-text");
  if (t) t.textContent = p.error ? `Échec : ${p.error}` : p.status || "";
  if (p.done || p.error) {
    bob.pulling = false;
    bobRefresh();
  }
}

function bobToggle(open) {
  show($("bob"), open);
  $("bob-open").setAttribute("aria-expanded", String(open));
  document.body.classList.toggle("bob-on", open);
  $("bob-open").classList.toggle("on", open);
  if (open) {
    bobQuestions();
    bobRefresh();
    renderBobLog();
    setTimeout(() => $("bob-q").focus(), 50);
  }
}
$("bob-open").addEventListener("click", () => bobToggle($("bob").hidden));
$("bob-close").addEventListener("click", () => bobToggle(false));
$("bob-form").addEventListener("submit", (e) => {
  e.preventDefault();
  const q = $("bob-q").value;
  $("bob-q").value = "";
  bobAsk(q);
});
$("bob-chips").addEventListener("click", (e) => {
  const b = e.target.closest(".chip-q");
  if (b) bobQuick(b.dataset.q, b.textContent);
});
$("bob-setup").addEventListener("click", async (e) => {
  const what = e.target.closest("[data-bob]") && e.target.closest("[data-bob]").dataset.bob;
  if (what === "check") bobRefresh();
  if (what === "pull" && bob.status) {
    bob.pulling = true;
    renderBobSetup();
    invoke("bob_pull", { model: bob.status.model }).catch(() => { bob.pulling = false; renderBobSetup(); });
  }
});
$("bob-save").addEventListener("click", async () => {
  await invoke("bob_settings", { model: $("bob-model").value, comments: $("bob-comments").checked }).catch(() => {});
  bobRefresh();
});

// --- Labo -------------------------------------------------------------------------
async function labRefresh() {
  try {
    const st = await invoke("lab_status");
    $("lab-on").checked = st.enabled;
    $("lab-status").textContent = `${st.games.toLocaleString("fr-FR")} parties simulées${st.enabled ? (st.running ? ", en cours" : ", démarre bientôt") : ", en pause"}`;
  } catch {
    $("lab-status").textContent = "";
  }
}
$("lab-on").addEventListener("change", async () => {
  await invoke("lab_settings", { enabled: $("lab-on").checked }).catch(() => {});
  labRefresh();
});

// --- Réglages -----------------------------------------------------------------------
$("hs-dir-save").addEventListener("click", async () => {
  try {
    const found = await invoke("set_hearthstone_dir", { dir: $("hs-dir").value });
    $("hs-dir-result").textContent = !$("hs-dir").value.trim()
      ? "Détection automatique rétablie."
      : found ? "Dossier enregistré : Hearthstone trouvé." : "Dossier enregistré, mais il ne contient ni dossier Logs ni Hearthstone.exe. Vérifie le chemin.";
  } catch (e) {
    $("hs-dir-result").textContent = `Enregistrement impossible : ${e}`;
  }
});

// --- Menu : une vue à la fois --------------------------------------------------------
const VIEWS = ["live", "progress", "lab", "settings"];
let view = "live";
let statsTimer = null;

function goto(v) {
  if (!VIEWS.includes(v)) return;
  view = v;
  for (const id of VIEWS) show($(`view-${id}`), id === v);
  document.querySelectorAll(".nav[data-view]").forEach((b) => {
    const on = b.dataset.view === v;
    b.classList.toggle("on", on);
    if (on) b.setAttribute("aria-current", "page");
    else b.removeAttribute("aria-current");
  });
  clearInterval(statsTimer);
  if (v === "progress" || v === "lab") {
    loadStats();
    statsTimer = setInterval(loadStats, 30000);
  }
  if (v === "lab") labRefresh();
}
document.querySelectorAll(".nav[data-view]").forEach((b) => b.addEventListener("click", () => goto(b.dataset.view)));
document.addEventListener("click", (e) => {
  const g = e.target.closest("[data-goto]");
  if (g) goto(g.dataset.goto);
});

// --- Plein écran (F11) ---------------------------------------------------------------
async function toggleFullscreen() {
  let on;
  if (TAURI) {
    try {
      on = await invoke("toggle_fullscreen");
    } catch {
      return;
    }
  } else if (document.fullscreenElement) {
    await document.exitFullscreen();
    on = false;
  } else {
    await document.documentElement.requestFullscreen().catch(() => {});
    on = !!document.fullscreenElement;
  }
  const use = on ? "#i-compress" : "#i-expand";
  document.querySelectorAll("#fs-btn use, #fs-btn2 use").forEach((u) => u.setAttribute("href", use));
  $("fs-btn").querySelector("span").textContent = on ? "Fenêtre" : "Plein écran";
  $("fs-btn2").lastChild.textContent = on ? "Revenir en fenêtre" : "Passer en plein écran";
}
$("fs-btn").addEventListener("click", toggleFullscreen);
$("fs-btn2").addEventListener("click", toggleFullscreen);
document.addEventListener("keydown", (e) => {
  if (e.key === "F11") {
    e.preventDefault();
    toggleFullscreen();
  }
});

// --- Statistiques du joueur, de l'IA et du labo ----------------------------------------
async function loadStats() {
  let st;
  try {
    st = TAURI ? await invoke("player_stats") : window.MOCK_STATS;
  } catch {
    st = null;
  }
  if (!st) return;
  renderProgress(st);
  renderLab(st);
}

const avg = (xs) => (xs.length ? xs.reduce((a, b) => a + b, 0) / xs.length : 0);
const date = (ts) => new Date(ts).toLocaleString("fr-FR", { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" });
const placeChip = (p, duo) => `<span class="place-chip${p === 1 ? " first" : p <= (duo ? 2 : 4) ? " good" : ""}">${p ? ordinal(p) : "?"}</span>`;
const tile = (value, label, lead) => `<div class="tile${lead ? " lead" : ""}"><b>${value}</b><span>${label}</span></div>`;

function renderProgress(st) {
  const games = (st.games || []).filter((g) => g.place > 0);
  const solo = games.filter((g) => !g.duo);
  const duo = games.filter((g) => g.duo);
  $("progress-sub").textContent = games.length
    ? `${games.length} partie${games.length > 1 ? "s" : ""} suivie${games.length > 1 ? "s" : ""} par l'app (${solo.length} en solo, ${duo.length} en Duo).`
    : "";
  if (!games.length) {
    setHTML($("progress-tiles"), "");
    const empty = `<p class="empty-state">Tes statistiques apparaîtront ici après ta première partie suivie par l'app.</p>`;
    for (const id of ["progress-chart", "progress-heroes", "progress-games", "progress-races", "progress-advice"]) setHTML($(id), empty);
    return;
  }
  const combats = games.reduce((a, g) => a + g.wins + g.ties + g.losses, 0);
  const wins = games.reduce((a, g) => a + g.wins, 0);
  const adv = games.reduce((a, g) => [a[0] + (g.advice ? g.advice[0] : 0), a[1] + (g.advice ? g.advice[1] : 0)], [0, 0]);
  setHTML($("progress-tiles"), [
    tile(games.length, "parties jouées"),
    solo.length ? tile(fr(avg(solo.map((g) => g.place))), "place moyenne en solo", true) : "",
    solo.length ? tile(`${pct(solo.filter((g) => g.place <= 4).length / solo.length)}<small>%</small>`, "de top 4 en solo") : "",
    duo.length ? tile(`${fr(avg(duo.map((g) => g.place)))}<small>/4</small>`, "place moyenne en Duo") : "",
    tile(games.filter((g) => g.place === 1).length, "parties gagnées"),
    combats ? tile(`${pct(wins / combats)}<small>%</small>`, `de combats gagnés (${num(combats)})`) : "",
    adv[1] ? tile(`${pct(adv[0] / adv[1])}<small>%</small>`, "de tours au niveau du conseil") : "",
  ].join(""));
  setHTML($("progress-chart"), placeChart(solo.slice(-30)) + (duo.length ? `<p class="chart-note">Le graphique montre tes parties en solo. En Duo : ${duo.length} partie${duo.length > 1 ? "s" : ""}, ${fr(avg(duo.map((g) => g.place)))}e place d'équipe en moyenne sur 4.</p>` : ""));

  // Par héros
  const by = (key) => {
    const m = new Map();
    for (const g of solo.length ? solo : games) {
      const k = key(g);
      if (!m.has(k)) m.set(k, []);
      m.get(k).push(g);
    }
    return [...m.entries()].sort((a, b) => b[1].length - a[1].length || avg(a[1].map((g) => g.place)) - avg(b[1].map((g) => g.place)));
  };
  setHTML($("progress-heroes"), `<table class="tbl"><thead><tr><th>Héros</th><th class="n">Parties</th><th class="n">Place moy.</th><th class="n">Meilleure</th></tr></thead><tbody>${
    by((g) => g.hero_name).slice(0, 8).map(([name, gs]) => `<tr><td><span class="who"><i style="background-image:url('${esc(gs[0].art || "")}')"></i>${esc(name || "?")}</span></td>
      <td class="n">${gs.length}</td><td class="n">${fr(avg(gs.map((g) => g.place)))}</td><td class="n">${placeChip(Math.min(...gs.map((g) => g.place)), gs[0].duo)}</td></tr>`).join("")
  }</tbody></table>`);
  setHTML($("progress-races"), `<table class="tbl"><thead><tr><th>Type principal en fin de partie</th><th class="n">Parties</th><th class="n">Place moy.</th></tr></thead><tbody>${
    by((g) => g.main_race || "").map(([r, gs]) => `<tr><td>${esc(RACE[r] || r || "Mélange")}</td><td class="n">${gs.length}</td><td class="n">${fr(avg(gs.map((g) => g.place)))}</td></tr>`).join("")
  }</tbody></table>`);

  // Dernières parties
  setHTML($("progress-games"), `<table class="tbl"><thead><tr><th>Date</th><th>Héros</th><th>Mode</th><th class="n">Place</th><th class="n">V / É / D</th><th class="n">Tours</th><th class="n">Conseil suivi</th><th class="n">Place prévue</th></tr></thead><tbody>${
    games.slice(-12).reverse().map((g) => `<tr><td>${date(g.ts)}</td><td><span class="who"><i style="background-image:url('${esc(g.art || "")}')"></i>${esc(g.hero_name || "?")}</span></td>
      <td>${g.duo ? "Duo" : "Solo"}</td><td class="n">${placeChip(g.place, g.duo)}</td><td class="n">${g.wins} / ${g.ties} / ${g.losses}</td><td class="n">${g.turns}</td>
      <td class="n">${g.advice && g.advice[1] ? `${g.advice[0]} / ${g.advice[1]}` : "–"}</td><td class="n">${g.forecast ? dec(g.forecast) : "–"}</td></tr>`).join("")
  }</tbody></table>`);

  // Le conseiller suivi ou non
  const pl = st.plans || {};
  const rate = (r) => (r && r[0] + r[1] + r[2] ? `${pct(r[0] / (r[0] + r[1] + r[2]))} %` : "–");
  setHTML($("progress-advice"), pl.turns ? `<div class="kv">
      <span>Tours où le plan conseillé a été suivi</span><b>${pl.followed} / ${pl.turns}</b>
      <span>Combats gagnés en suivant le plan</span><b>${rate(pl.followed_results)}</b>
      <span>Combats gagnés en jouant autrement</span><b>${rate(pl.ignored_results)}</b>
      ${adv[1] ? `<span>Tours au niveau du conseil (débriefs)</span><b>${adv[0]} / ${adv[1]}</b>` : ""}</div>`
    : `<p class="empty-state">Pas encore assez de tours joués avec le conseiller.</p>`);
}

/** Places en solo, partie après partie : une colonne par partie, plus haute quand la place est meilleure. */
function placeChart(games) {
  if (!games.length) return `<p class="empty-state">Pas encore de partie en solo.</p>`;
  const W = 1120, H = 250, L = 40, B = 26, T = 18;
  const ph = H - B - T;
  const y = (v) => T + ph - (v / 8) * ph; // v = 9 - place : 1 (8e) à 8 (1re)
  const slot = (W - L) / Math.max(games.length, 8);
  const bw = Math.min(24, slot * 0.6);
  const ticks = [[1, "1re"], [4, "4e"], [8, "8e"]].map(([p, t]) => `<line class="grid-line" x1="${L}" x2="${W}" y1="${y(9 - p)}" y2="${y(9 - p)}"/><text class="ax" x="${L - 8}" y="${y(9 - p) + 4}" text-anchor="end">${t}</text>`).join("");
  const ref = `<line class="ref" x1="${L}" x2="${W}" y1="${y(4.5)}" y2="${y(4.5)}"/><text class="ax" x="${W}" y="${y(4.5) - 6}" text-anchor="end">top 4</text>`;
  const bars = games.map((g, i) => {
    const v = 9 - g.place;
    const x = L + i * slot + (slot - bw) / 2;
    const top = y(v), base = y(0);
    const r = Math.min(4, (base - top) / 2);
    const d = `M${x},${base}V${top + r}a${r},${r} 0 0 1 ${r},${-r}h${bw - 2 * r}a${r},${r} 0 0 1 ${r},${r}V${base}z`;
    const tip = `${date(g.ts)} · ${g.hero_name} : ${ordinal(g.place)} place, ${g.wins} victoires sur ${g.wins + g.ties + g.losses} combats`;
    const last = i === games.length - 1 ? `<text class="lbl" x="${x + bw / 2}" y="${top - 6}" text-anchor="middle">${ordinal(g.place)}</text>` : "";
    return `<g><title>${esc(tip)}</title><rect class="hit" x="${L + i * slot}" y="${T}" width="${slot}" height="${ph}"/><path class="bar${g.place > 4 ? " low" : ""}" d="${d}"/>${last}</g>`;
  }).join("");
  const first = `<text class="ax" x="${L}" y="${H - 6}">${date(games[0].ts).split(" ")[0]}</text>`;
  const lastd = `<text class="ax" x="${W}" y="${H - 6}" text-anchor="end">${date(games[games.length - 1].ts).split(" ")[0]}</text>`;
  return `<svg viewBox="0 0 ${W} ${H}" role="img" aria-label="Places des ${games.length} dernières parties en solo">${ticks}${ref}${bars}${first}${lastd}</svg>`;
}

/** Calibration : victoires réelles selon la victoire prédite par le simulateur. */
function calibChart(cal) {
  const pts = (cal || []).map(([n, w], i) => ({ i, n, w })).filter((p) => p.n > 0);
  if (!pts.length) return `<p class="empty-state">Les premiers combats arrivent avec ta prochaine partie.</p>`;
  const W = 860, H = 300, L = 48, B = 30, T = 14, R = 14;
  const x = (v) => L + v * (W - L - R), y = (v) => T + (1 - v) * (H - T - B);
  const grid = [0, 0.5, 1].map((v) => `<line class="grid-line" x1="${L}" x2="${W - R}" y1="${y(v)}" y2="${y(v)}"/><text class="ax" x="${L - 8}" y="${y(v) + 4}" text-anchor="end">${pct(v)} %</text>`).join("");
  const xt = [0, 0.5, 1].map((v) => `<text class="ax" x="${x(v)}" y="${H - 8}" text-anchor="middle">${pct(v)} %</text>`).join("");
  const dots = pts.map((p) => {
    const real = p.w / p.n;
    return `<g><title>Prédit ${p.i * 10}–${p.i * 10 + 10} % : ${p.n} combat${p.n > 1 ? "s" : ""}, ${pct(real)} % gagnés</title><circle class="dot" cx="${x(p.i / 10 + 0.05)}" cy="${y(real)}" r="${Math.min(9, 4 + Math.sqrt(p.n))}"/></g>`;
  }).join("");
  return `<svg viewBox="0 0 ${W} ${H}" role="img" aria-label="Victoires réelles selon la victoire prédite">${grid}${xt}<line class="diag" x1="${x(0)}" y1="${y(0)}" x2="${x(1)}" y2="${y(1)}"/>${dots}</svg>
    <p class="chart-note">Chaque point : les combats où le simulateur annonçait tant de victoire (en bas), et la part réellement gagnée (à gauche). Sur la diagonale, il voit juste ; au-dessus, il te sous-estime.</p>`;
}

function renderLab(st) {
  const p = st.projections || {};
  const lab = st.lab || {};
  $("lab-sub").textContent = `${num(st.combats || 0)} combats et ${(st.games || []).length} parties appris, ${num(st.logs || 0)} journaux relus.`;
  setHTML($("lab-tiles"), [
    tile(st.accuracy != null ? `${pct(st.accuracy)}<small>%</small>` : "–", "de combats où l'issue la plus probable était la bonne", true),
    tile(num(st.combats || 0), "combats appris"),
    tile(st.net_active ? "actif" : `${Math.min(st.samples || 0, st.min_samples || 40)}<small>/${st.min_samples || 40}</small>`, st.net_active ? "réseau de neurones : corrige les estimations" : "réseau de neurones en apprentissage"),
    tile(p.n ? `${pct(p.inside / p.n)}<small>%</small>` : "–", p.n ? `boards adverses dans la fourchette projetée (écart ×${fr(p.err, 2)})` : "projections pas encore vérifiées"),
    tile(num(lab.games || 0), "parties simulées au labo"),
    tile(num(st.tavern_effects || 0), "effets de cartes mesurés dans tes parties"),
  ].join(""));
  setHTML($("lab-calib"), calibChart(st.calibration));
  const fc = last && (last.advice || []).find((a) => a.plugin === "lab" && a.key === "forecast");
  setHTML($("lab-box"), `<div class="kv">
      <span>Parties simulées (solo et Duo)</span><b>${num(lab.games || 0)}</b>
      <span>État</span><b>${lab.enabled ? (lab.running ? "en cours" : "démarre bientôt") : "en pause"}</b>
      ${fc ? `<span>Dernière place prévue (tour ${fc.data.turn})</span><b>${dec(fc.data.place)}${fc.data.duo ? "/4" : ""}</b>` : ""}
    </div>
    <p class="chart-note">Le labo joue des parties entières avec des bots qui suivent les règles du jeu et les effets mesurés dans tes parties. Il se recale tout seul sur les boards que tu croises, et sert à la place prévue affichée pendant la partie. Hors partie, il fait aussi les essais des spécialistes.</p>`);
  setHTML($("ai-issues"), (st.issues || []).map((i) =>
    `<li class="sev${i.severity}"><b>${esc(i.title)}</b>${i.count > 1 ? ` <small>×${i.count}</small>` : ""}<small class="sev">${SEVERITY[i.severity] || ""}</small><span>${esc(i.detail)}</span></li>`).join("")
    || `<li><span>Rien à signaler.</span></li>`);
  const more = st.issue_count > (st.issues || []).length ? `${st.issue_count} points au total. ` : "";
  $("ai-report").textContent = st.report ? `${more}Rapport complet : ${st.report}` : "";
  setHTML($("ai-experts"), (st.experts || []).map((x) =>
    `<li class="${esc(x.status)}"><b>${esc(x.name)}</b><small>${esc(x.category)}</small><small class="state">${esc(x.status_label)}</small><span>${esc(x.headline)}</span></li>`).join(""));
  $("ai-experts-note").textContent = st.report ? `Récaps détaillés dans le dossier « specialistes » à côté du rapport.` : "";
}

// --- Mises à jour -------------------------------------------------------------------
async function checkUpdate() {
  try {
    const u = await invoke("check_update");
    if (!u) return;
    $("update-text").textContent = `Version ${u.version} disponible.`;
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

// --- Démarrage ----------------------------------------------------------------------
async function start() {
  if (!TAURI) {
    if (window.MOCK_PAYLOAD) render(window.MOCK_PAYLOAD);
    return;
  }
  await TAURI.event.listen("payload", (e) => render(e.payload));
  await TAURI.event.listen("bob", (e) => onBob(e.payload));
  await TAURI.event.listen("bob-pull", (e) => onBobPull(e.payload));
  bobRefresh();
  setInterval(bobRefresh, 60000);
  render(await invoke("get_payload"));
  invoke("get_settings").then((s) => {
    $("hs-dir").value = s.hearthstone_dir || "";
    $("bob-model").value = s.bob_model || "qwen3:8b";
    $("bob-comments").checked = s.bob_comments !== false;
  });
  invoke("app_version").then((v) => { $("version").textContent = v; });
  checkUpdate();
  setInterval(checkUpdate, 6 * 3600 * 1000);
}
start();
