//! `intfloat/multilingual-e5-small` (or another model of the e5 family) with candle, on the
//! processor. The directory holds config.json, tokenizer.json and model.safetensors as published.

use std::path::Path;

use candle_core::{DType, Device, Tensor};
use candle_nn::VarBuilder;
use candle_transformers::models::{bert, xlm_roberta};
use tokenizers::{EncodeOptions, Tokenizer, TruncationParams};

use super::engine::{DIMENSIONS, Embedder, Text};

/// The start of a topic says what it is about; more would only take longer.
const MOST_TOKENS: usize = 256;

/// The small model is a BERT with the vocabulary of XLM-RoBERTa, the larger ones are
/// XLM-RoBERTa: config.json says which.
enum Network {
    Bert(bert::BertModel),
    XlmRoberta(xlm_roberta::XLMRobertaModel),
}

pub struct Model {
    name: String,
    network: Network,
    tokenizer: Tokenizer,
    options: EncodeOptions,
}

impl Model {
    pub fn load(directory: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(directory.join("config.json"))
            .map_err(|e| format!("config.json: {e}"))?;
        let config: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| format!("config.json: {e}"))?;
        if config["hidden_size"].as_u64() != Some(DIMENSIONS as u64) {
            return Err(format!("the model must give {DIMENSIONS} numbers"));
        }
        let tokenizer = tokenizers::from_file(directory.join("tokenizer.json"))
            .map_err(|e| format!("tokenizer.json: {e}"))?;
        let weights = directory.join("model.safetensors");
        // SAFETY: the file is mapped while it is read. It belongs to the deployment and is
        // replaced only by a new release in another directory, never changed in place.
        let vars =
            unsafe { VarBuilder::from_mmaped_safetensors(&[&weights], DType::F32, &Device::Cpu) }
                .map_err(|e| format!("model.safetensors: {e}"))?;
        let network = if config["model_type"] == "xlm-roberta" {
            let config: xlm_roberta::Config =
                serde_json::from_value(config).map_err(|e| format!("config.json: {e}"))?;
            // Published with or without the name of the whole network in front.
            let vars = if vars.contains_tensor("roberta.embeddings.word_embeddings.weight") {
                vars.pp("roberta")
            } else {
                vars
            };
            xlm_roberta::XLMRobertaModel::new(&config, vars).map(Network::XlmRoberta)
        } else {
            let config: bert::Config =
                serde_json::from_value(config).map_err(|e| format!("config.json: {e}"))?;
            bert::BertModel::load(vars, &config).map(Network::Bert)
        }
        .map_err(|e| format!("model.safetensors: {e}"))?;
        let mut truncation = TruncationParams::default();
        truncation.max_length = MOST_TOKENS;
        let model = Self {
            // The size of the file tells two models apart without reading 470 MB again.
            name: format!(
                "e5-{DIMENSIONS}-{}",
                std::fs::metadata(&weights).map_or(0, |file| file.len())
            ),
            network,
            tokenizer,
            options: EncodeOptions::default()
                .without_padding()
                .with_truncation(truncation),
        };
        // A model that cannot answer is better known at the start.
        model.embed(Text::Query, "ready")?;
        Ok(model)
    }

    fn forward(&self, ids: &[u32]) -> candle_core::Result<Vec<f32>> {
        let ids = Tensor::new(ids, &Device::Cpu)?.unsqueeze(0)?;
        let types = ids.zeros_like()?;
        let mask = ids.ones_like()?;
        let states = match &self.network {
            Network::Bert(network) => network.forward(&ids, &types, Some(&mask))?,
            Network::XlmRoberta(network) => {
                network.forward(&ids, &mask, &types, None, None, None)?
            }
        };
        // One text without padding: the mean of its tokens, then length 1.
        let mean = states.mean(1)?.squeeze(0)?;
        let length = mean.sqr()?.sum_all()?.sqrt()?.to_scalar::<f32>()?;
        (mean / f64::from(length.max(1e-12)))?.to_vec1()
    }
}

impl Embedder for Model {
    fn name(&self) -> &str {
        &self.name
    }

    fn embed(&self, kind: Text, text: &str) -> Result<Vec<f32>, String> {
        let prefix = match kind {
            Text::Query => "query: ",
            Text::Passage => "passage: ",
        };
        let encodings = self
            .tokenizer
            .encode(format!("{prefix}{text}"), &self.options)
            .wait()
            .map_err(|e| e.to_string())?;
        let ids = encodings
            .first()
            .map(|e| e.ids())
            .filter(|ids| !ids.is_empty())
            .ok_or("the text has no token")?;
        self.forward(ids).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use candle_nn::VarMap;
    use serde_json::json;

    /// The files of a model of the same shape with random numbers: one small layer and a few
    /// words. The real model cannot be downloaded where the tests run.
    fn write(directory: &Path, kind: &str, hidden: usize) {
        let words = ["query", "passage", ":", "ready", "ssh", "vps", "how", "to"];
        let mut vocabulary = vec![
            json!(["<s>", 0.0]),
            json!(["<pad>", 0.0]),
            json!(["</s>", 0.0]),
            json!(["<unk>", 0.0]),
            json!(["▁", -4.0]),
        ];
        for word in words {
            vocabulary.push(json!([word, -3.0]));
            vocabulary.push(json!([format!("▁{word}"), -2.0]));
        }
        let config = json!({
            "model_type": kind, "vocab_size": vocabulary.len(), "hidden_size": hidden, "num_hidden_layers": 1,
            "num_attention_heads": 4, "intermediate_size": 64, "hidden_act": "gelu", "hidden_dropout_prob": 0.1,
            "attention_probs_dropout_prob": 0.1, "max_position_embeddings": 514, "type_vocab_size": 2,
            "initializer_range": 0.02, "layer_norm_eps": 1e-12, "pad_token_id": 1,
            "position_embedding_type": "absolute", "use_cache": true,
        });
        let special = |id: u32, content: &str| json!({ "id": id, "content": content, "single_word": false, "lstrip": false, "rstrip": false, "normalized": false, "special": true });
        let piece = |id: &str| json!({ "SpecialToken": { "id": id, "type_id": 0 } });
        let sequence = |id: &str| json!({ "Sequence": { "id": id, "type_id": 0 } });
        let tokenizer = json!({
            "version": "1.0", "truncation": null, "padding": null,
            "added_tokens": [special(0, "<s>"), special(1, "<pad>"), special(2, "</s>"), special(3, "<unk>")],
            "normalizer": null,
            "pre_tokenizer": { "type": "Sequence", "pretokenizers": [{ "type": "WhitespaceSplit" }, { "type": "Metaspace", "replacement": "▁", "add_prefix_space": true }] },
            "post_processor": { "type": "TemplateProcessing",
                "single": [piece("<s>"), sequence("A"), piece("</s>")],
                "pair": [piece("<s>"), sequence("A"), piece("</s>"), piece("</s>"), sequence("B"), piece("</s>")],
                "special_tokens": { "<s>": { "id": "<s>", "ids": [0], "tokens": ["<s>"] }, "</s>": { "id": "</s>", "ids": [2], "tokens": ["</s>"] } } },
            "decoder": { "type": "Metaspace", "replacement": "▁", "add_prefix_space": true },
            "model": { "type": "Unigram", "unk_id": 3, "vocab": vocabulary },
        });
        std::fs::write(directory.join("config.json"), config.to_string()).unwrap();
        std::fs::write(directory.join("tokenizer.json"), tokenizer.to_string()).unwrap();
        let map = VarMap::new();
        let vars = VarBuilder::from_varmap(&map, DType::F32, &Device::Cpu);
        if kind == "bert" {
            let config: bert::Config = serde_json::from_value(config).unwrap();
            bert::BertModel::load(vars, &config).unwrap();
        } else {
            let config: xlm_roberta::Config = serde_json::from_value(config).unwrap();
            xlm_roberta::XLMRobertaModel::new(&config, vars.pp("roberta")).unwrap();
        }
        map.save(directory.join("model.safetensors")).unwrap();
    }

    #[test]
    fn both_families_give_unit_vectors() {
        for kind in ["bert", "xlm-roberta"] {
            let directory = tempfile::tempdir().unwrap();
            write(directory.path(), kind, DIMENSIONS);
            let model = Model::load(directory.path()).unwrap();
            let one = model.embed(Text::Query, "how to ssh").unwrap();
            assert_eq!(one.len(), DIMENSIONS);
            let length: f32 = one.iter().map(|x| x * x).sum();
            assert!((length - 1.0).abs() < 1e-4, "{kind}: {length}");
            // The same text gives the same numbers; the kind of text and its order change them.
            assert_eq!(one, model.embed(Text::Query, "how to ssh").unwrap());
            assert_ne!(one, model.embed(Text::Passage, "how to ssh").unwrap());
            assert_ne!(one, model.embed(Text::Query, "ssh to how").unwrap());
            // Longer than the network accepts: cut, not refused.
            assert_eq!(
                model
                    .embed(Text::Passage, &"vps ".repeat(3000))
                    .unwrap()
                    .len(),
                DIMENSIONS
            );
        }
    }

    #[test]
    fn the_mean_of_all_tokens() {
        let directory = tempfile::tempdir().unwrap();
        write(directory.path(), "bert", DIMENSIONS);
        let model = Model::load(directory.path()).unwrap();
        let encodings = model
            .tokenizer
            .encode("query: ssh", &model.options)
            .wait()
            .unwrap();
        let ids = encodings[0].ids();
        // <s> ▁query : ▁ssh </s>
        assert_eq!((ids[0], ids[ids.len() - 1]), (0, 2));
        assert!(!ids.contains(&3), "{ids:?}");
        let Network::Bert(network) = &model.network else {
            panic!("a BERT was written")
        };
        let input = Tensor::new(ids, &Device::Cpu)
            .unwrap()
            .unsqueeze(0)
            .unwrap();
        let states = network
            .forward(&input, &input.zeros_like().unwrap(), None)
            .unwrap()
            .squeeze(0)
            .unwrap()
            .to_vec2::<f32>()
            .unwrap();
        let mean: Vec<f32> = (0..DIMENSIONS)
            .map(|at| states.iter().map(|token| token[at]).sum::<f32>() / states.len() as f32)
            .collect();
        let length = mean.iter().map(|x| x * x).sum::<f32>().sqrt();
        for (wanted, got) in mean.iter().zip(model.embed(Text::Query, "ssh").unwrap()) {
            assert!((wanted / length - got).abs() < 1e-4);
        }
    }

    #[test]
    fn a_wrong_directory_is_an_error() {
        let directory = tempfile::tempdir().unwrap();
        assert!(Model::load(directory.path()).is_err());
        write(directory.path(), "bert", 128);
        let error = Model::load(directory.path()).err().unwrap();
        assert!(error.contains("384"), "{error}");
        write(directory.path(), "bert", DIMENSIONS);
        std::fs::write(directory.path().join("model.safetensors"), b"nothing").unwrap();
        assert!(Model::load(directory.path()).is_err());
    }
}
