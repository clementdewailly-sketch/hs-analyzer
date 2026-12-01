//! Petit réseau de neurones (perceptron multicouche) entraîné en local.
//! Couches cachées tanh, sortie softmax, perte d'entropie croisée, optimiseur Adam.
//! Volontairement minimal : quelques milliers de paramètres, entraînement en millisecondes.

use rand::rngs::SmallRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Layer {
    inputs: usize,
    outputs: usize,
    /// Poids en ligne : w[o * inputs + i]
    w: Vec<f64>,
    b: Vec<f64>,
    // moments d'Adam
    mw: Vec<f64>,
    vw: Vec<f64>,
    mb: Vec<f64>,
    vb: Vec<f64>,
}

impl Layer {
    fn new(inputs: usize, outputs: usize, rng: &mut SmallRng) -> Self {
        let scale = (6.0 / (inputs + outputs) as f64).sqrt(); // initialisation de Xavier
        Layer {
            inputs,
            outputs,
            w: (0..inputs * outputs).map(|_| rng.gen_range(-scale..scale)).collect(),
            b: vec![0.0; outputs],
            mw: vec![0.0; inputs * outputs],
            vw: vec![0.0; inputs * outputs],
            mb: vec![0.0; outputs],
            vb: vec![0.0; outputs],
        }
    }

    fn forward(&self, x: &[f64]) -> Vec<f64> {
        (0..self.outputs)
            .map(|o| self.b[o] + self.w[o * self.inputs..(o + 1) * self.inputs].iter().zip(x).map(|(w, x)| w * x).sum::<f64>())
            .collect()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Mlp {
    layers: Vec<Layer>,
    step: u64,
}

const BETA1: f64 = 0.9;
const BETA2: f64 = 0.999;
const EPS: f64 = 1e-8;

pub fn softmax(z: &[f64]) -> Vec<f64> {
    let max = z.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let e: Vec<f64> = z.iter().map(|v| (v - max).exp()).collect();
    let s: f64 = e.iter().sum();
    e.iter().map(|v| v / s).collect()
}

impl Mlp {
    /// `sizes` : entrées, couches cachées…, sorties (ex. [12, 16, 3]).
    pub fn new(sizes: &[usize], seed: u64) -> Self {
        let mut rng = SmallRng::seed_from_u64(seed);
        Mlp { layers: sizes.windows(2).map(|w| Layer::new(w[0], w[1], &mut rng)).collect(), step: 0 }
    }

    pub fn inputs(&self) -> usize {
        self.layers.first().map_or(0, |l| l.inputs)
    }

    /// Activations de chaque couche (entrée comprise) ; la dernière est la sortie softmax.
    fn activations(&self, x: &[f64]) -> Vec<Vec<f64>> {
        let mut acts = vec![x.to_vec()];
        for (i, l) in self.layers.iter().enumerate() {
            let z = l.forward(acts.last().unwrap());
            let a = if i + 1 == self.layers.len() { softmax(&z) } else { z.iter().map(|v| v.tanh()).collect() };
            acts.push(a);
        }
        acts
    }

    pub fn predict(&self, x: &[f64]) -> Vec<f64> {
        self.activations(x).pop().unwrap_or_default()
    }

    /// Un pas de gradient sur un exemple ; renvoie la perte (entropie croisée) avant le pas.
    pub fn train(&mut self, x: &[f64], target: &[f64], lr: f64) -> f64 {
        let acts = self.activations(x);
        let out = acts.last().unwrap();
        let loss = -target.iter().zip(out).map(|(t, p)| t * p.max(1e-12).ln()).sum::<f64>();
        // Softmax + entropie croisée : le gradient de sortie est p − y.
        let mut delta: Vec<f64> = out.iter().zip(target).map(|(p, t)| p - t).collect();
        self.step += 1;
        let (c1, c2) = (1.0 - BETA1.powi(self.step as i32), 1.0 - BETA2.powi(self.step as i32));
        for li in (0..self.layers.len()).rev() {
            let input = &acts[li];
            // Gradient pour la couche précédente (avant de modifier les poids)
            let prev: Vec<f64> = if li > 0 {
                let l = &self.layers[li];
                (0..l.inputs)
                    .map(|i| {
                        let g: f64 = (0..l.outputs).map(|o| l.w[o * l.inputs + i] * delta[o]).sum();
                        g * (1.0 - input[i] * input[i]) // dérivée de tanh
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let l = &mut self.layers[li];
            for o in 0..l.outputs {
                for i in 0..l.inputs {
                    let k = o * l.inputs + i;
                    let g = delta[o] * input[i];
                    l.mw[k] = BETA1 * l.mw[k] + (1.0 - BETA1) * g;
                    l.vw[k] = BETA2 * l.vw[k] + (1.0 - BETA2) * g * g;
                    l.w[k] -= lr * (l.mw[k] / c1) / ((l.vw[k] / c2).sqrt() + EPS);
                }
                let g = delta[o];
                l.mb[o] = BETA1 * l.mb[o] + (1.0 - BETA1) * g;
                l.vb[o] = BETA2 * l.vb[o] + (1.0 - BETA2) * g * g;
                l.b[o] -= lr * (l.mb[o] / c1) / ((l.vb[o] / c2).sqrt() + EPS);
            }
            delta = prev;
        }
        loss
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learns_xor() {
        let data = [([0.0, 0.0], 0), ([0.0, 1.0], 1), ([1.0, 0.0], 1), ([1.0, 1.0], 0)];
        let mut net = Mlp::new(&[2, 8, 2], 7);
        for _ in 0..2000 {
            for (x, y) in &data {
                let mut t = [0.0; 2];
                t[*y] = 1.0;
                net.train(x, &t, 0.02);
            }
        }
        for (x, y) in &data {
            assert!(net.predict(x)[*y] > 0.9, "{x:?} -> {:?}", net.predict(x));
        }
    }
}
