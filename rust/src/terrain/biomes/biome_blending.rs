use super::biome_settings::{BiomeFields, BiomeSettings};

pub fn biome_weight(biome: &BiomeSettings, fields: BiomeFields) -> f64 {
    if !biome.enabled {
        return 0.0;
    }
    let width = biome.blend_width;
    let low = if biome.threshold_min <= 0.0 || width == 0.0 {
        f64::from(fields.elevation >= biome.threshold_min)
    } else {
        smoothstep(
            biome.threshold_min - width,
            biome.threshold_min + width,
            fields.elevation,
        )
    };
    let high = if biome.threshold_max >= 1.0 || width == 0.0 {
        f64::from(fields.elevation <= biome.threshold_max)
    } else {
        1.0 - smoothstep(
            biome.threshold_max - width,
            biome.threshold_max + width,
            fields.elevation,
        )
    };
    low * high
}

pub fn normalized_weights_into(
    biomes: &[BiomeSettings],
    fields: BiomeFields,
    weights: &mut Vec<f64>,
) {
    weights.resize(biomes.len(), 0.0);
    let mut total = 0.0;
    for (biome, weight) in biomes.iter().zip(weights.iter_mut()) {
        *weight = biome_weight(biome, fields);
        total += *weight;
    }
    if total > 1.0 {
        for weight in weights {
            *weight /= total;
        }
    }
}

fn smoothstep(edge0: f64, edge1: f64, value: f64) -> f64 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::{biome_weight, normalized_weights_into};
    use crate::terrain::biomes::biome_settings::{BiomeFields, BiomeSettings};

    #[test]
    fn thresholds_have_smooth_transitions_and_exclusive_ranges() {
        let biome = BiomeSettings {
            threshold_min: 0.25,
            threshold_max: 0.75,
            blend_width: 0.1,
            ..BiomeSettings::default()
        };
        let fields = |elevation| BiomeFields {
            elevation,
            erosion: 0.0,
            temperature: 0.0,
            humidity: 0.0,
        };
        assert_eq!(biome_weight(&biome, fields(0.05)), 0.0);
        assert_eq!(biome_weight(&biome, fields(0.5)), 1.0);
        assert_eq!(biome_weight(&biome, fields(0.95)), 0.0);
        assert!(biome_weight(&biome, fields(0.2)) > 0.0);
        assert!(biome_weight(&biome, fields(0.8)) > 0.0);
    }

    #[test]
    fn overlapping_biomes_are_normalized() {
        let first = BiomeSettings::default();
        let second = BiomeSettings::default();
        let mut weights = Vec::new();
        normalized_weights_into(
            &[first, second],
            BiomeFields {
                elevation: 0.5,
                erosion: 0.0,
                temperature: 0.0,
                humidity: 0.0,
            },
            &mut weights,
        );
        assert_eq!(weights, vec![0.5, 0.5]);
    }

    #[test]
    fn normalized_weights_change_smoothly_across_biome_edges() {
        let low = BiomeSettings {
            threshold_max: 0.5,
            blend_width: 0.1,
            ..BiomeSettings::default()
        };
        let high = BiomeSettings {
            threshold_min: 0.5,
            blend_width: 0.1,
            ..BiomeSettings::default()
        };
        let biomes = [low, high];
        let fields = |elevation| BiomeFields {
            elevation,
            erosion: 0.0,
            temperature: 0.0,
            humidity: 0.0,
        };
        let mut before = Vec::new();
        let mut at = Vec::new();
        let mut after = Vec::new();
        normalized_weights_into(&biomes, fields(0.499), &mut before);
        normalized_weights_into(&biomes, fields(0.5), &mut at);
        normalized_weights_into(&biomes, fields(0.501), &mut after);

        assert!(before[0] > at[0] && at[0] > after[0]);
        assert!((before[0] - after[0]).abs() < 0.02);
        assert!((at.iter().sum::<f64>() - 1.0).abs() < 1e-12);
    }
}
