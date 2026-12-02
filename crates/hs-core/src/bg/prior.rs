//! Boards adverses typiques par tour, appris au labo (parties de bots calées sur les vraies parties
//! de Bébou). Généré par `tools/lab_prior.py` : ne pas modifier à la main.

/// Quantiles des stats moyennes par serviteur
pub const PRIOR_QS: [f64; 5] = [0.1, 0.25, 0.5, 0.75, 0.9];

/// Par tour : quantiles (PRIOR_QS) des stats moyennes par serviteur, puis taille moyenne
pub const PRIOR: [([f64; 5], f64); 16] = [
    ([4.0, 5.0, 5.0, 6.0, 6.0], 1.00), // tour 0 : comme le tour 1
    ([4.0, 5.0, 5.0, 6.0, 6.0], 1.00), // tour 1 : 32000 boards du labo
    ([4.0, 5.0, 5.0, 6.0, 6.0], 1.25), // tour 2 : 32000 boards du labo
    ([4.5, 5.0, 6.0, 6.5, 7.0], 2.00), // tour 3 : 32000 boards du labo
    ([5.0, 5.5, 6.0, 6.5, 7.0], 3.97), // tour 4 : 32000 boards du labo
    ([6.0, 6.7, 8.0, 10.3, 14.2], 5.76), // tour 5 : 32000 boards du labo
    ([6.7, 7.6, 10.4, 15.0, 23.0], 6.85), // tour 6 : 32000 boards du labo
    ([7.7, 9.4, 13.7, 21.1, 34.0], 6.95), // tour 7 : 31999 boards du labo
    ([9.7, 13.3, 20.1, 33.4, 56.1], 6.96), // tour 8 : 31822 boards du labo
    ([13.9, 19.8, 31.1, 53.3, 91.3], 6.98), // tour 9 : 28858 boards du labo
    ([21.1, 30.4, 48.1, 83.3, 146.1], 6.99), // tour 10 : 24293 boards du labo
    ([31.7, 45.6, 72.2, 124.9, 219.2], 6.99), // tour 11 : tour 10 x1.5^1
    ([47.6, 68.5, 108.3, 187.4, 328.8], 7.00), // tour 12 : tour 10 x1.5^2
    ([71.4, 102.7, 162.5, 281.1, 493.2], 7.00), // tour 13 : tour 10 x1.5^3
    ([107.0, 154.0, 243.7, 421.6, 739.8], 7.00), // tour 14 : tour 10 x1.5^4
    ([160.6, 231.1, 365.6, 632.5, 1109.8], 7.00), // tour 15 : tour 10 x1.5^5
];
