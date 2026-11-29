pub mod opengraph;
pub mod twitter;

#[cfg(test)]
mod opengraph_tests;
#[cfg(test)]
mod twitter_tests;

pub use opengraph::extract as extract_opengraph;
pub use twitter::{
    extract as extract_twitter, extract_with_fallback as extract_twitter_with_fallback,
};
