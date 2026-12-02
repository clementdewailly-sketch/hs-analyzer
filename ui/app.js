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
  renderAi(p.ai, !s);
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
    ${s.duo ? `<span class="phase duo" title="Les conseils sont calculés comme en solo pour l'instant">Mode Duo, conseils approximatifs</span>` : ""}`);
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
  let topTitle, top, topPills = "", mine = s.board, mineTitle = "Ton board";

  if (shop) {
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
    top = tav.offers.length
      ? tav.offers.map((m, i) => {
          const o = rec && rec.offers.find((x) => x.index === i && x.card_id === m.card_id);
          return minion(m, { badge: offerBadge(o), cls: [tav.frozen && "frozen", o && o.in_best && "picked"].filter(Boolean).join(" ") });
        }).join("")
      : `<span class="empty">La taverne est vide.</span>`;
    if (tav.spells && tav.spells.length) topPills += tav.spells.map((n) => pill(esc(n), "", "Sort de taverne")).join("");
  } else if (showFight) {
    const name = fight.title.replace(/^Combat contre /, "");
    topTitle = `Board de ${name}`;
    top = board(fight.data.opp_board, "Aucun serviteur.");
    mine = fight.data.my_board;
    mineTitle = s.phase === "over" ? `Ton board au dernier combat` : "Ton board";
  } else {
    const kb = s.next_opponent_board;
    topTitle = s.next_opponent ? `Board de ${s.next_opponent.name}` : "Board adverse";
    top = board(kb && kb.board, "Visible au premier affrontement.");
  }

  $("top-title").textContent = topTitle;
  setHTML($("top-pills"), topPills);
  setHTML($("top-board"), top);
  $("seam").classList.toggle("versus", !!showFight && !shop);
  $("mine-title").textContent = mineTitle;
  setHTML($("me-pills"), [power(s.hero_power), ...(s.trinkets || []).map(power)].filter(Boolean).join(""));
  setHTML($("my-board"), board(mine, "Aucun serviteur sur ton board."));
  const hand = shop ? s.hand || [] : [];
  show($("row-hand"), hand.length > 0);
  setHTML($("hand-board"), board(hand, ""));
}

function offerBadge(o) {
  if (!o) return `<div class="badges"></div>`;
  const parts = [];
  if (o.in_best) parts.push(`<span class="pick">Conseillé</span>`);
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
        const what = st.kind === "upgrade" ? st.name.toLowerCase() : esc(st.name);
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
  sub += " Les cris de guerre et les effets d'or ne sont pas encore évalués.";
  $("plan-sub").textContent = sub;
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
  if (d && d.lobby && d.lobby.length) items.push(`<li><small>Types vus dans la partie : ${d.lobby.map((r) => RACE[r] || r).join(", ")}.</small></li>`);
  show($("card-odds"), items.length > 0);
  setHTML($("odds"), items.join(""));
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

function renderAi(ai, idle) {
  if (!ai) {
    show($("card-ai"), false);
    $("idle-ai").textContent = "";
    return;
  }
  const learned = `Appris de ${num(ai.combats)} combat${ai.combats > 1 ? "s" : ""} et ${ai.games} partie${ai.games > 1 ? "s" : ""}.`;
  const acc = ai.accuracy != null ? ` Le simulateur a vu juste dans ${pct(ai.accuracy)} % des combats.` : "";
  const net = ai.net_active
    ? " Son réseau de neurones corrige désormais les estimations."
    : ai.samples < ai.min_samples
      ? ` Réseau de neurones en apprentissage (${ai.samples} / ${ai.min_samples} combats).`
      : " Son réseau de neurones ne fait pas encore mieux que le simulateur : il continue d'apprendre.";
  $("idle-ai").textContent = `Bob, ton IA locale : ${learned}${acc}`;
  show($("card-ai"), !idle);
  $("ai-status").textContent = learned + acc + net;
  setHTML($("ai-issues"), (ai.issues || []).map((i) =>
    `<li class="sev${i.severity}"><b>${esc(i.title)}</b>${i.count > 1 ? ` <small>×${i.count}</small>` : ""}<small class="sev">${SEVERITY[i.severity] || ""}</small><span>${esc(i.detail)}</span></li>`).join(""));
  const more = ai.issue_count > (ai.issues || []).length ? `${ai.issue_count} problèmes au total. ` : "";
  $("ai-report").textContent = ai.report ? `${more}Rapport complet : ${ai.report}` : "";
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
$("settings-btn").addEventListener("click", () => {
  const open = $("settings").hidden;
  $("settings").hidden = !open;
  $("settings-btn").setAttribute("aria-expanded", String(open));
  if (open) labRefresh();
});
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
