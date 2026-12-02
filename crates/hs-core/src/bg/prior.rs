//! Boards adverses typiques par tour, appris au labo (parties de bots calées sur les vraies parties
//! de Bébou). Généré par `tools/lab_prior.py` : ne pas modifier à la main.

/// Quantiles des stats moyennes par serviteur
pub const PRIOR_QS: [f64; 5] = [0.1, 0.25, 0.5, 0.75, 0.9];

/// Par tour : quantiles (PRIOR_QS) des stats moyennes par serviteur, puis taille moyenne
pub const PRIOR: [([f64; 5], f64); 16] = [
    ([4.0, 5.0, 6.0, 6.0, 9.0], 1.00), // tour 0 : comme le tour 1
    ([4.0, 5.0, 6.0, 6.0, 9.0], 1.00), // tour 1 : 32000 boards du labo
    ([4.0, 5.0, 6.0, 7.5, 13.0], 1.25), // tour 2 : 32000 boards du labo
    ([5.0, 5.5, 6.5, 9.0, 12.0], 2.00), // tour 3 : 32000 boards du labo
    ([5.5, 6.2, 7.8, 10.0, 12.5], 3.98), // tour 4 : 32000 boards du labo
    ([5.8, 6.8, 9.0, 11.8, 14.7], 5.77), // tour 5 : 32000 boards du labo
    ([6.3, 7.7, 11.1, 14.7, 18.4], 6.85), // tour 6 : 32000 boards du labo
    ([7.0, 9.6, 14.3, 19.7, 25.0], 6.96), // tour 7 : 31992 boards du labo
    ([10.0, 14.7, 20.9, 29.1, 38.9], 6.97), // tour 8 : 31075 boards du labo
    ([16.3, 22.6, 31.7, 43.7, 60.4], 6.98), // tour 9 : 27182 boards du labo
    ([24.9, 33.4, 46.7, 65.6, 97.0], 6.99), // tour 10 : 23438 boards du labo
    ([37.3, 50.2, 70.1, 98.4, 145.5], 7.00), // tour 11 : tour 10 x1.5^1
    ([55.9, 75.3, 105.1, 147.5, 218.2], 7.00), // tour 12 : tour 10 x1.5^2
    ([83.9, 112.9, 157.7, 221.3, 327.4], 7.00), // tour 13 : tour 10 x1.5^3
    ([125.8, 169.3, 236.5, 332.0, 491.1], 7.00), // tour 14 : tour 10 x1.5^4
    ([188.8, 254.0, 354.7, 497.9, 736.6], 7.00), // tour 15 : tour 10 x1.5^5
];
