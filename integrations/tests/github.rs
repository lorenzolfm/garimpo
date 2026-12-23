fn issue(number: u64, extra: &serde_json::Value) -> serde_json::Value {
    let mut issue = serde_json::json!({
        "number": number,
        "title": "Quotes get stuck",
        "state": "open",
        "user": {"login": "someone"},
        "labels": [{"name": "bug"}],
        "created_at": "2026-12-01T00:00:00Z",
        "updated_at": "2026-12-02T00:00:00Z",
        "comments": 2,
        "html_url": "https://github.com/acme/shop/issues/1",
        "body": "token=hunter2 fails",
    });
    for (name, value) in extra.as_object().into_iter().flatten() {
        issue[name] = value.clone();
    }
    issue
}

#[test]
fn a_list_skips_pull_requests_among_the_issues_and_names_nobody() {
    let pull = issue(2, &serde_json::json!({"pull_request": {"url": "u"}}));
    let list = serde_json::json!([
        issue(1, &serde_json::json!({})),
        pull,
        issue(3, &serde_json::json!({})),
        issue(4, &serde_json::json!({}))
    ]);
    assert!(!integrations::github::parse_list(list.clone(), 3).unwrap().truncated);
    let integrations::github::Listed { items: found, truncated } =
        integrations::github::parse_list(list, 2).unwrap();
    assert!(truncated);
    let numbers: Vec<Option<u64>> = found.iter().map(|item| item.number).collect();
    assert_eq!(numbers, [Some(1), Some(3)]);
    assert_eq!(found[0].body, "token=[REDACTED] fails");
    assert_eq!(found[0].labels, ["bug"]);
    let shown = serde_json::to_string(&found).unwrap();
    assert!(!shown.contains("someone") && !shown.contains("hunter2"), "{shown}");
}

#[test]
fn issues_hidden_behind_a_full_page_of_pull_requests_are_not_the_whole_list() {
    let pull = issue(2, &serde_json::json!({"pull_request": {"url": "u"}}));
    for (pulls, truncated) in [
        (integrations::github::FETCHED_PER_LIST - 1, true),
        (integrations::github::FETCHED_PER_LIST - 2, false),
    ] {
        let mut list = vec![pull.clone(); pulls];
        list.push(issue(1, &serde_json::json!({})));
        let found = integrations::github::parse_list(list.into(), 5).unwrap();
        assert_eq!((found.items.len(), found.truncated), (1, truncated), "{pulls}");
    }
}

#[test]
fn the_state_tells_merged_draft_and_prerelease_apart() {
    for (extra, expected) in [
        (serde_json::json!({}), Some("open")),
        (serde_json::json!({"draft": true}), Some("draft")),
        (
            serde_json::json!({"state": "closed", "merged_at": "2026-12-03T00:00:00Z"}),
            Some("merged"),
        ),
        (serde_json::json!({"state": "closed", "draft": true}), Some("closed")),
        (serde_json::json!({"state": null, "prerelease": true}), Some("prerelease")),
        (serde_json::json!({"state": null, "tag_name": "v1", "title": null}), None),
    ] {
        let item = integrations::github::parse_one(issue(1, &extra)).unwrap();
        assert_eq!(item.state.as_deref(), expected, "{extra}");
    }
    let pull = issue(2, &serde_json::json!({"pull_request": {"url": "u"}}));
    assert_eq!(integrations::github::parse_one(pull), Err(integrations::github::Unreadable));
}

#[test]
fn a_release_is_named_by_its_tag_and_long_text_is_clipped() {
    let long = "it is ".repeat(integrations::github::EXCERPT_CHARS_MAX);
    let release = serde_json::json!([{
        "tag_name": "v1.2.0", "name": null, "draft": false, "prerelease": false,
        "created_at": "2026-12-01T00:00:00Z", "published_at": "2026-12-02T00:00:00Z",
        "html_url": "https://github.com/acme/shop/releases/tag/v1.2.0", "body": long,
    }]);
    let found = integrations::github::parse_list(release, 30).unwrap().items;
    assert_eq!((found[0].title.as_str(), found[0].tag.as_deref()), ("v1.2.0", Some("v1.2.0")));
    assert_eq!(found[0].created_at, "2026-12-02T00:00:00Z");
    assert_eq!(found[0].body.chars().count(), integrations::github::EXCERPT_CHARS_MAX + 1);
    let comments = vec![serde_json::json!({"created_at": "t", "body": "b"}); 40];
    let comments = integrations::github::parse_comments(comments.into()).unwrap();
    assert_eq!(comments.len(), integrations::github::COMMENTS_MAX);
}

#[test]
fn discussions_come_from_graphql_and_an_error_answer_is_unreadable() {
    let one = serde_json::json!({
        "number": 7, "title": "How?", "body": "Like so", "url": "u",
        "createdAt": "2026-12-01T00:00:00Z", "updatedAt": "2026-12-02T00:00:00Z",
        "closed": false, "isAnswered": true, "category": {"name": "Q&A"},
        "labels": {"nodes": [{"name": "help"}]},
        "comments": {"totalCount": 1, "nodes": [{"createdAt": "t", "body": "secret=hunter2"}]},
    });
    let list = serde_json::json!({"data": {"repository": {"discussions": {"nodes": [one]}}}});
    let none = integrations::github::parse_discussions(list.clone(), 0).unwrap();
    assert_eq!((none.items.len(), none.truncated), (0, true));
    let integrations::github::Listed { items: found, truncated } =
        integrations::github::parse_discussions(list, 5).unwrap();
    assert!(!truncated);
    assert_eq!((found[0].number, found[0].answered), (Some(7), Some(true)));
    assert_eq!(found[0].category.as_deref(), Some("Q&A"));
    let single = serde_json::json!({"data": {"repository": {"discussion": one}}});
    let (item, comments) = integrations::github::parse_discussion(single).unwrap();
    assert_eq!((item.comments, comments[0].body.as_str()), (Some(1), "secret=[REDACTED]"));
    for answer in [
        serde_json::json!({"data": {"repository": null}, "errors": [{"type": "FORBIDDEN"}]}),
        serde_json::json!({"data": {"repository": {"discussion": null}}}),
        serde_json::json!({"message": "Bad credentials"}),
    ] {
        let found = integrations::github::parse_discussion(answer);
        assert_eq!(found, Err(integrations::github::Unreadable));
    }
    let asked = integrations::github::discussion_query("acme", "shop\") { x }", 7);
    assert!(!asked["query"].as_str().unwrap().contains("shop"));
    assert_eq!(asked["variables"]["name"], "shop\") { x }");
}
