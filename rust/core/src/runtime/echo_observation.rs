//! Debug-only classification for the isolated Echo gateway trials.
use lasso_catalog::{FetchFailure, FetchFailureKind};
use std::io::Write;

fn category(kind: Option<FetchFailureKind>) -> &'static str {
    kind.map_or("catalog_refused", |kind| kind.code())
}

pub(super) fn report(error: &(dyn std::error::Error + 'static), mut sink: impl Write) {
    let kind = error.downcast_ref::<FetchFailure>().map(FetchFailure::kind);
    let _ = writeln!(sink, "echo-acquisition {}", category(kind));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_closed_catalog_categories_cross_the_trial_boundary() {
        use FetchFailureKind::*;
        for (kind, expected) in [
            (RateLimited, "catalog_rate_limited"),
            (NetworkUnavailable, "catalog_network_unavailable"),
            (UpstreamUnavailable, "catalog_upstream_unavailable"),
            (HttpRefused, "catalog_http_refused"),
            (DownloadTooLarge, "catalog_download_too_large"),
            (TransportRejected, "catalog_transport_rejected"),
        ] {
            assert_eq!(category(Some(kind)), expected);
        }
        let error = std::io::Error::other("private sentinel catalog_rate_limited");
        let mut output = Vec::new();
        report(&error, &mut output);
        assert_eq!(output, b"echo-acquisition catalog_refused\n");
        report(&error, &mut [] as &mut [u8]);
    }
}
