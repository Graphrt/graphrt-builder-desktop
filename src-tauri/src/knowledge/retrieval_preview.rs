//! "Test retrieval" on the knowledge screen: the passages an agent would get for a
//! question, ranked, with how they were found.
//!
//! The search is the one agent runs make (chatbots and `knowledge-retrieval`
//! steps without their own settings): the same [`KnowledgeBaseRetriever`], the
//! knowledge base's embedder and hybrid weights, the keyword fallback, its
//! "Passages per answer" as top-k and its "Ignore matches below" threshold.
//! Passages under the threshold are returned flagged instead of dropped, so
//! people see why an agent got nothing.

use std::collections::{HashMap, HashSet};

use graphrt_rag::{Hit, HybridWeights, RetrievalRequest, CHAR_END_KEY, CHAR_START_KEY};
use serde::{Deserialize, Serialize};

use super::models::{KnowledgeDocument, MAX_PASSAGES_PER_ANSWER};
use super::records::{self, StoredKnowledgeBase};
use super::retrieval::{
    keys_for_runs, passage_pages, KeywordFallback, KnowledgeBaseRetriever, SearchMode, METADATA_SOURCE_ID,
    METADATA_SOURCE_NAME,
};
use super::KnowledgeService;
use crate::error::{AppError, AppResult};

/// Most passages one test returns.
pub const MAX_PREVIEW_PASSAGES: usize = 50;

/// Share of each signal in the ranking, in percent (they add up to 100).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeightShares {
    pub vector: u8,
    pub keyword: u8,
}

impl WeightShares {
    fn of(weights: HybridWeights) -> Self {
        let total = weights.vector.max(0.0) + weights.keyword.max(0.0);
        if total <= 0.0 {
            return Self { vector: 100, keyword: 0 };
        }
        // Rounded share of 100, so the conversion cannot overflow.
        let vector = (weights.vector.max(0.0) / total * 100.0).round().clamp(0.0, 100.0) as u8;
        Self { vector, keyword: 100 - vector }
    }
}

/// One passage of a test, best first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewPassage {
    /// 1 for the best match.
    pub rank: u32,
    pub id: String,
    pub score: f32,
    /// Scores under "Ignore matches below": agents never get this passage.
    pub below_threshold: bool,
    /// Ranked after the passages an agent gets ("Passages per answer").
    pub beyond_agent_limit: bool,
    pub source_id: Option<String>,
    pub document_id: String,
    /// File name, path inside the folder, or page address.
    pub document_name: String,
    /// The document was cut with older chunking settings.
    pub document_needs_reindex: bool,
    pub heading: Option<String>,
    pub pages: Vec<u32>,
    pub char_start: Option<u64>,
    pub char_end: Option<u64>,
    pub chunk_index: Option<u64>,
    pub text: String,
    /// Words of the question found in the passage, as the keyword index splits them (lower case).
    pub matched_terms: Vec<String>,
}

/// What a test found, and how.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetrievalPreview {
    pub knowledge_base_id: String,
    pub query: String,
    pub mode: SearchMode,
    pub weights: WeightShares,
    /// Set when vectors were wanted but the search ranked by keywords only.
    pub fallback: Option<KeywordFallback>,
    /// Passages asked for.
    pub top_k: u32,
    /// "Passages per answer": what agents ask for.
    pub agent_top_k: u32,
    /// "Ignore matches below" (0 to 1).
    pub min_score: f64,
    /// Some documents were cut with older chunking settings ("Index again").
    pub needs_reindex: bool,
    /// Passages in the knowledge base; 0 means nothing is indexed (yet).
    pub passage_count: u64,
    pub passages: Vec<PreviewPassage>,
}

fn metadata_text(hit: &Hit, key: &str) -> Option<String> {
    hit.metadata.get(key).and_then(serde_json::Value::as_str).map(str::to_owned)
}

fn metadata_u64(hit: &Hit, key: &str) -> Option<u64> {
    hit.metadata.get(key).and_then(serde_json::Value::as_u64)
}

/// Words of `query` that occur in `text`, in question order: the terms graphrt's keyword search
/// looks up (tokenized like its BM25 index, without stopwords such as "the" or "tidak").
pub(super) fn matched_terms(query: &str, text: &str) -> Vec<String> {
    let in_text: HashSet<String> = graphrt_rag::tokenize(text).into_iter().collect();
    let mut seen = HashSet::new();
    graphrt_rag::keyword_terms(query)
        .into_iter()
        .filter(|term| in_text.contains(term) && seen.insert(term.clone()))
        .collect()
}

fn to_u32(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// Builds the result rows; `documents` maps (source id, document id) to the listed document.
fn to_passages(
    hits: Vec<Hit>,
    query: &str,
    min_score: f64,
    agent_top_k: usize,
    documents: &HashMap<(String, String), KnowledgeDocument>,
) -> Vec<PreviewPassage> {
    hits.into_iter()
        .enumerate()
        .map(|(index, hit)| {
            let source_id = metadata_text(&hit, METADATA_SOURCE_ID);
            let document =
                source_id.as_ref().and_then(|source| documents.get(&(source.clone(), hit.document_id.clone())));
            let document_name = document
                .map(|document| document.name.clone())
                .or_else(|| metadata_text(&hit, METADATA_SOURCE_NAME))
                .unwrap_or_else(|| hit.title.clone());
            PreviewPassage {
                rank: to_u32(index + 1),
                below_threshold: f64::from(hit.score) < min_score,
                beyond_agent_limit: index >= agent_top_k,
                document_needs_reindex: document.is_some_and(|document| document.needs_reindex),
                heading: metadata_text(&hit, "heading").filter(|heading| !heading.trim().is_empty()),
                pages: passage_pages(&hit.metadata),
                char_start: metadata_u64(&hit, CHAR_START_KEY),
                char_end: metadata_u64(&hit, CHAR_END_KEY),
                chunk_index: metadata_u64(&hit, "chunk_index"),
                matched_terms: matched_terms(query, &hit.content),
                document_name,
                source_id,
                document_id: hit.document_id,
                id: hit.id,
                score: hit.score,
                text: hit.content,
            }
        })
        .collect()
}

impl KnowledgeService {
    /// The documents the hits come from, per source (one database read per source).
    fn documents_of(&self, hits: &[Hit]) -> HashMap<(String, String), KnowledgeDocument> {
        let source_ids: HashSet<String> =
            hits.iter().filter_map(|hit| metadata_text(hit, METADATA_SOURCE_ID)).collect();
        let mut documents = HashMap::new();
        for source_id in source_ids {
            match self.list_source_documents(&source_id) {
                Ok(listed) => documents.extend(
                    listed
                        .into_iter()
                        .map(|document| ((document.source_id.clone(), document.document_id.clone()), document)),
                ),
                // A source removed meanwhile: its passages keep the name stored with them.
                Err(error) => log::warn!("could not list the documents of {source_id}: {error}"),
            }
        }
        documents
    }

    /// Searches one knowledge base the way agent runs do and explains the result.
    /// `top_k` defaults to the knowledge base's "Passages per answer".
    ///
    /// # Errors
    /// `NotFound` for an unknown knowledge base, `Internal` when the search fails.
    pub async fn preview_retrieval(
        &self,
        knowledge_base_id: &str,
        query: &str,
        top_k: Option<usize>,
    ) -> AppResult<RetrievalPreview> {
        let stored: StoredKnowledgeBase = records::get_knowledge_base(&self.db, knowledge_base_id)?;
        let summary = self.knowledge_base_summary(knowledge_base_id)?;
        let agent_top_k = stored.settings.passages_per_answer.clamp(1, MAX_PASSAGES_PER_ANSWER);
        let agent_limit = usize::try_from(agent_top_k).unwrap_or(1);
        let top_k = top_k.unwrap_or(agent_limit).clamp(1, MAX_PREVIEW_PASSAGES);
        let query = query.trim();
        let keys = keys_for_runs(&self.credentials, &self.db, std::slice::from_ref(&stored));
        // Without the threshold: weak passages come back flagged (agent runs drop them after
        // the same top-k, so the passages agents get are exactly the unflagged ones).
        let retriever = KnowledgeBaseRetriever::new(&stored, &keys, false)?;
        let request = RetrievalRequest::new(query, vec![stored.id.clone()]).top_k(top_k);
        let outcome = if query.is_empty() {
            None
        } else {
            Some(
                retriever
                    .retrieve_reporting(&request)
                    .await
                    .map_err(|error| AppError::Internal(format!("knowledge search failed: {error}")))?,
            )
        };
        let weights = outcome.as_ref().map_or_else(
            || keys.setup_for(stored.settings.embedding).map(|setup| setup.effective_weights(HybridWeights::default())),
            |outcome| Ok(outcome.weights),
        )?;
        let fallback = outcome.as_ref().and_then(|outcome| outcome.fallback);
        let hits = outcome.map(|outcome| outcome.hits).unwrap_or_default();
        let documents = self.documents_of(&hits);
        Ok(RetrievalPreview {
            knowledge_base_id: stored.id.clone(),
            query: query.to_owned(),
            mode: SearchMode::of(weights),
            weights: WeightShares::of(weights),
            fallback,
            top_k: to_u32(top_k),
            agent_top_k,
            min_score: stored.settings.min_score,
            needs_reindex: summary.needs_reindex,
            passage_count: summary.passage_count,
            passages: to_passages(hits, query, stored.settings.min_score, agent_limit, &documents),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matched_terms_follow_the_keyword_index_and_the_question_order() {
        assert_eq!(
            matched_terms("Ongkir untuk pesanan KECIL? ongkir", "Pesanan kecil dikenai ongkir Rp10.000"),
            vec!["ongkir", "pesanan", "kecil"]
        );
        assert!(matched_terms("refund", "Pembayaran lewat transfer").is_empty());
        assert_eq!(
            matched_terms("Is the food permissible?", "Our team leaves once the food is served"),
            vec!["food"],
            "stopwords are not keyword matches"
        );
    }

    #[test]
    fn weight_shares_add_up_to_one_hundred() {
        assert_eq!(
            WeightShares::of(HybridWeights { vector: 0.7, keyword: 0.3 }),
            WeightShares { vector: 70, keyword: 30 }
        );
        assert_eq!(
            WeightShares::of(HybridWeights { vector: 0.0, keyword: 1.0 }),
            WeightShares { vector: 0, keyword: 100 }
        );
        assert_eq!(
            WeightShares::of(HybridWeights { vector: 0.0, keyword: 0.0 }),
            WeightShares { vector: 100, keyword: 0 }
        );
    }

    #[test]
    fn search_modes_follow_the_weights() {
        assert_eq!(SearchMode::of(HybridWeights { vector: 0.4, keyword: 0.6 }), SearchMode::Hybrid);
        assert_eq!(SearchMode::of(HybridWeights { vector: 0.0, keyword: 1.0 }), SearchMode::Keyword);
        assert_eq!(SearchMode::of(HybridWeights { vector: 1.0, keyword: 0.0 }), SearchMode::Vector);
    }

    fn hit(id: &str, score: f32) -> Hit {
        let mut metadata = graphrt_rag::Metadata::new();
        metadata.insert(METADATA_SOURCE_ID.into(), "src".into());
        metadata.insert(METADATA_SOURCE_NAME.into(), "menu.pdf".into());
        metadata.insert(graphrt_rag::PAGE_KEY.into(), 3.into());
        metadata.insert(CHAR_START_KEY.into(), 120.into());
        metadata.insert(CHAR_END_KEY.into(), 180.into());
        metadata.insert("heading".into(), "Delivery".into());
        Hit {
            id: id.into(),
            dataset_id: "kb".into(),
            document_id: "doc".into(),
            title: "menu.pdf".into(),
            content: "Free delivery above 50 boxes".into(),
            score,
            metadata,
        }
    }

    #[test]
    fn rows_flag_weak_passages_and_those_past_the_agent_limit() {
        let rows =
            to_passages(vec![hit("a", 0.9), hit("b", 0.5), hit("c", 0.2)], "free delivery", 0.3, 2, &HashMap::new());
        assert_eq!(rows.iter().map(|row| row.rank).collect::<Vec<_>>(), vec![1, 2, 3]);
        assert_eq!(rows.iter().map(|row| row.below_threshold).collect::<Vec<_>>(), vec![false, false, true]);
        assert_eq!(rows.iter().map(|row| row.beyond_agent_limit).collect::<Vec<_>>(), vec![false, false, true]);
        let first = &rows[0];
        assert_eq!(first.document_name, "menu.pdf", "falls back to the stored source name");
        assert_eq!((first.pages.clone(), first.char_start, first.char_end), (vec![3], Some(120), Some(180)));
        assert_eq!(first.heading.as_deref(), Some("Delivery"));
        assert_eq!(first.matched_terms, vec!["free", "delivery"]);
    }
}
