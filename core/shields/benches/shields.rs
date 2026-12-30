//! Benchmarks for the shields hot paths: deciding a request, and building
//! a matcher or WebKit rules from an EasyList-sized list.
//!
//! Run with `cargo bench -p pb-shields`. The list is synthetic (no network,
//! no third-party list text in the repo) but has EasyList's mix of rule
//! kinds and roughly its size.

#![allow(clippy::unwrap_used, missing_docs)]

use std::hint::black_box;

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use ed25519_dalek::{Signer, SigningKey};
use pb_ports::RuleFormat;
use pb_shields::{
    BlockingStrategy, DangerousSites, FilterList, ListCategory, Matcher, PageScripts, ParamRules,
    Redirects, RequestInfo, ResourceType, Resources, TrustedKeys, bundle_body,
    bundle_signing_message, compile, verify_bundle,
};

/// Rules: 30k domain rules, 2k path rules, 1k exceptions, 1k with options.
fn list() -> FilterList {
    let mut text = String::with_capacity(1_200_000);
    for i in 0..30_000 {
        text.push_str(&format!("||ad{i}.example^\n"));
    }
    for i in 0..2_000 {
        text.push_str(&format!("/banner{i}/*\n"));
    }
    for i in 0..1_000 {
        text.push_str(&format!("@@||ad{i}.example/consent.js\n"));
    }
    for i in 0..1_000 {
        text.push_str(&format!("||track{i}.example^$third-party,image\n"));
    }
    FilterList::new(text).unwrap()
}

fn requests() -> Vec<RequestInfo> {
    let page = "https://news.example/world/story";
    vec![
        RequestInfo::new("https://ad123.example/b.js", page, ResourceType::Script),
        RequestInfo::new("https://news.example/app.js", page, ResourceType::Script),
        RequestInfo::new(
            "https://img.news.example/hero.jpg",
            page,
            ResourceType::Image,
        ),
        RequestInfo::new("https://track77.example/p.gif", page, ResourceType::Image),
        RequestInfo::new(
            "https://news.example/banner1999/x.png",
            page,
            ResourceType::Image,
        ),
        RequestInfo::new("https://ad5.example/consent.js", page, ResourceType::Script),
        RequestInfo::new(
            "https://cdn.example/lib.js?v=1234567890",
            page,
            ResourceType::Script,
        ),
        RequestInfo::new("https://api.news.example/feed", page, ResourceType::Xhr),
    ]
}

fn bench(c: &mut Criterion) {
    let matcher = Matcher::new(vec![list()]).unwrap();
    let reqs = requests();

    c.bench_function("matcher_decide_8_requests", |b| {
        b.iter(|| {
            for r in &reqs {
                black_box(matcher.decide(black_box(r)));
            }
        });
    });

    // Redirect rules on the same list: a redirected request, one whose
    // redirect is excepted, and one that matches only a redirect-rule
    // (ADR 0014). `adblock-rust` builds the stand-in for all three.
    let mut redirect_text = list().into_text();
    redirect_text.push_str("||analytics.example^$script,redirect=noop.js\n");
    redirect_text.push_str("@@||analytics.example/ok.js$script\n");
    redirect_text.push_str("||cdn.example/lib.js$script,redirect-rule=noop.js\n");
    let noop = r#"[{"name":"noop.js","aliases":[],"kind":{"mime":"application/javascript"},"content":"KGZ1bmN0aW9uKCl7fSkoKTs="}]"#;
    let redirecting = Matcher::new(vec![FilterList::new(redirect_text).unwrap()])
        .unwrap()
        .with_redirects(Redirects::parse(noop).unwrap());
    let page = "https://news.example/";
    let redirect_reqs = [
        RequestInfo::new(
            "https://analytics.example/ga.js",
            page,
            ResourceType::Script,
        ),
        RequestInfo::new(
            "https://analytics.example/ok.js",
            page,
            ResourceType::Script,
        ),
        RequestInfo::new("https://cdn.example/lib.js", page, ResourceType::Script),
    ];
    c.bench_function("matcher_decide_3_redirect_matches", |b| {
        b.iter(|| {
            for r in &redirect_reqs {
                black_box(redirecting.decide(black_box(r)));
            }
        });
    });

    // A page opens a new tab: pop-up rules live in an engine of their own.
    let mut popup_text = list().into_text();
    for i in 0..3_000 {
        popup_text.push_str(&format!("||pop{i}.example^$popup\n"));
    }
    let popups = Matcher::new(vec![FilterList::new(popup_text).unwrap()]).unwrap();
    let popup_req = RequestInfo::new("https://pop77.example/w?z=1", page, ResourceType::Popup);
    c.bench_function("matcher_decide_popup", |b| {
        b.iter(|| black_box(popups.decide(black_box(&popup_req))));
    });

    // 10k generic and 10k site-specific cosmetic rules, as in EasyList.
    let mut cosmetic_text = String::with_capacity(600_000);
    for i in 0..10_000 {
        cosmetic_text.push_str(&format!("##.ad-slot-{i}\n"));
        cosmetic_text.push_str(&format!("site{i}.example##.promo-{i}\n"));
    }
    // The benchmarked site also has rules for the content script to run.
    for i in 0..20 {
        cosmetic_text.push_str(&format!("site42.example##.card-{i}:has-text(Sponsored)\n"));
        cosmetic_text.push_str(&format!("site42.example##.wall-{i}:style(margin: 0)\n"));
    }
    // Generic rules that are not plain class or id selectors come back for
    // every page.
    for i in 0..3_000 {
        cosmetic_text.push_str(&format!("##div[data-ad-slot=\"s{i}\"]\n"));
    }
    let cosmetic = Matcher::new(vec![FilterList::new(cosmetic_text).unwrap()]).unwrap();
    let classes: Vec<String> = (0..200).map(|i| format!("ad-slot-{}", i * 37)).collect();
    let ids: Vec<String> = (0..50).map(|i| format!("el{i}")).collect();
    c.bench_function("page_cosmetics_23k_rules", |b| {
        b.iter(|| cosmetic.page_cosmetics(black_box("https://site42.example/story")));
    });
    let page = cosmetic.page_cosmetics("https://site42.example/story");
    c.bench_function("generic_cosmetics_250_names", |b| {
        b.iter(|| cosmetic.generic_cosmetics(&page, black_box(&classes), black_box(&ids)));
    });

    // EasyList-sized rules plus 2k scriptlet rules (uBlock filters have
    // about that many) and 300 resources.
    let mut with_scriptlets = list().into_text();
    for i in 0..2_000 {
        with_scriptlets.push_str(&format!(
            "site{i}.example##+js(set-constant, flag{i}, false)\n"
        ));
    }
    let scripted = vec![FilterList::new(with_scriptlets).unwrap()];
    let resources = || {
        let one = |i: usize| {
            format!(
                r#"{{"name":"s{i}.js","kind":"template","content":"ZnVuY3Rpb24gc2V0Q29uc3RhbnQobmFtZSwgdmFsdWUpIHsgd2luZG93W25hbWVdID0gdmFsdWU7IH0="}}"#
            )
        };
        let mut json = String::from(
            r#"[{"name":"set-constant.js","kind":"template","content":"ZnVuY3Rpb24gc2V0Q29uc3RhbnQobmFtZSwgdmFsdWUpIHsgd2luZG93W25hbWVdID0gdmFsdWU7IH0="}"#,
        );
        for i in 0..300 {
            json.push(',');
            json.push_str(&one(i));
        }
        json.push(']');
        Resources::parse(&json).unwrap()
    };
    let scripts = PageScripts::new(&scripted, resources());
    c.bench_function("page_script_2k_scriptlets", |b| {
        b.iter(|| scripts.script_for(black_box("https://site42.example/story")));
    });

    // 34k blocking rules plus 1,000 `$removeparam` rules (500 global, 500
    // scoped to a site), as in the big lists.
    let with_params = {
        let mut text = list().text().to_owned();
        for i in 0..500 {
            text.push_str(&format!(
                "$removeparam=trk{i}\n||site{i}.example^$removeparam=ref{i}\n"
            ));
        }
        vec![FilterList::new(text).unwrap()]
    };
    let params = ParamRules::new(&with_params);
    c.bench_function("param_rules_clean_1k_rules", |b| {
        b.iter(|| {
            black_box(params.clean(
                black_box("https://site42.example/story?id=9&trk7=a&ref42=b&utm_campaign=c"),
                "",
            ))
        });
    });

    let mut sites = b"PBSITES1".to_vec();
    for i in 0..260_000_u64 {
        sites.extend_from_slice(&(i << 40).to_be_bytes());
    }
    let dangerous = DangerousSites::parse(&sites).unwrap();
    c.bench_function("dangerous_site_lookup_260k", |b| {
        b.iter(|| dangerous.contains(black_box("a.long.name.on.some-site.example.co.uk")));
    });

    let mut slow = c.benchmark_group("build");
    slow.bench_function("dangerous_sites_parse_260k", |b| {
        b.iter(|| DangerousSites::parse(black_box(&sites)).unwrap());
    });
    slow.sample_size(10);
    slow.bench_function("matcher_new_34k_rules", |b| {
        b.iter_batched(
            || vec![list()],
            |l| Matcher::new(l).unwrap(),
            BatchSize::LargeInput,
        );
    });
    slow.bench_function("webkit_compile_34k_rules", |b| {
        let webkit = BlockingStrategy::Declarative(RuleFormat::WebKitContentRules);
        b.iter_batched(
            || vec![list()],
            |l| compile(webkit, l).unwrap(),
            BatchSize::LargeInput,
        );
    });
    slow.bench_function("gecko_compile_34k_rules", |b| {
        let gecko = BlockingStrategy::Declarative(RuleFormat::GeckoExtension);
        b.iter_batched(
            || vec![list()],
            |l| compile(gecko, l).unwrap(),
            BatchSize::LargeInput,
        );
    });
    slow.bench_function("cosmetics_only_34k_rules", |b| {
        b.iter_batched(
            || vec![list()],
            |l| Matcher::cosmetics_only(l).unwrap(),
            BatchSize::LargeInput,
        );
    });
    slow.bench_function("page_scripts_new_36k_rules", |b| {
        b.iter_batched(
            resources,
            |r| PageScripts::new(black_box(&scripted), r),
            BatchSize::LargeInput,
        );
    });
    slow.bench_function("param_rules_new_35k_lines", |b| {
        b.iter(|| ParamRules::new(black_box(&with_params)));
    });
    slow.bench_function("verify_bundle_1_2mb", |b| {
        // Fixed test seed: this key signs nothing outside benchmarks.
        let key = SigningKey::from_bytes(&[42; 32]);
        let keys = TrustedKeys::new(&[key.verifying_key().to_bytes()]).unwrap();
        let mut bundle = bundle_body(1, &[(ListCategory::AdsAndTrackers, list().text())]).unwrap();
        let sig = key.sign(&bundle_signing_message(&bundle));
        bundle.extend_from_slice(&sig.to_bytes());
        b.iter(|| verify_bundle(black_box(&bundle), &keys, None).unwrap());
    });
    slow.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
