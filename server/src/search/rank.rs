//! Joins several ranked lists of topics into one.

use std::collections::HashMap;

/// A topic found, and where: the position of the post that matched (1 or none: the topic itself).
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub topic: i64,
    pub position: Option<i32>,
}

/// The usual constant of reciprocal rank fusion: the first places of a list count more than the
/// next ones, without one list deciding alone.
const K: f64 = 60.0;

/// Reciprocal rank fusion. Each list has its best topic first. The post shown for a topic is the
/// one of the first list that has the topic.
pub fn fuse(lists: Vec<Vec<Hit>>) -> Vec<Hit> {
    let mut scores: HashMap<i64, (f64, Hit)> = HashMap::new();
    for list in lists {
        for (index, hit) in list.into_iter().enumerate() {
            let points = 1.0 / (K + index as f64 + 1.0);
            scores
                .entry(hit.topic)
                .and_modify(|(score, _)| *score += points)
                .or_insert((points, hit));
        }
    }
    let mut hits: Vec<(f64, Hit)> = scores.into_values().collect();
    // Equal scores: the newer topic, so that the order never changes between two requests.
    hits.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.topic.cmp(&a.1.topic)));
    hits.into_iter().map(|(_, hit)| hit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(topics: &[i64]) -> Vec<Hit> {
        topics
            .iter()
            .map(|topic| Hit {
                topic: *topic,
                position: None,
            })
            .collect()
    }

    fn topics(hits: Vec<Hit>) -> Vec<i64> {
        hits.iter().map(|hit| hit.topic).collect()
    }

    #[test]
    fn found_twice_comes_first() {
        // 3 is second in both lists, 1 and 2 are first in one only.
        assert_eq!(
            topics(fuse(vec![list(&[1, 3]), list(&[2, 3])])),
            [3, 2, 1]
        );
        assert_eq!(topics(fuse(vec![list(&[5, 4])])), [5, 4]);
        assert_eq!(topics(fuse(vec![])), [0i64; 0]);
    }

    #[test]
    fn the_first_list_names_the_post() {
        let words = vec![Hit {
            topic: 1,
            position: Some(4),
        }];
        let hits = fuse(vec![words, list(&[1])]);
        assert_eq!(hits[0].position, Some(4));
    }
}
