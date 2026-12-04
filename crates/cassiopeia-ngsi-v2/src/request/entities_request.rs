use crate::{
    api_root::ApiRoot,
    entity::builtin_attribute::BuiltinAttribute,
    paging::page_position::PagePosition,
    request::{
        broker_resource::BrokerResource,
        forwarding_guard::ForwardingGuard,
        query_statements::query_statements,
        query_value::NGSI_V2_QUERY_VALUE,
        read_span::ReadSpan,
    },
    selection::read_selection::Selection,
    settings::page_size::PageSize,
};
use cassiopeia_query_value::query_value::query_value;
use strum::{IntoEnumIterator, IntoStaticStr};
use url::Url;

/// The builtin metadata asked for beside every other metadata of an attribute: when the attribute
/// was created and last modified.
const METADATA: &str = "dateCreated,dateModified,*";

/// What orders every page after the read's key: the id, then the type. A broker does not order the
/// entities that tie under `orderBy`, and the same query can return them in another order when it is
/// repeated (Orion's API specification, Orion 4.7.0, "Ordering Results" and "Ties"), so the id and
/// the type make the order the same on every request.
const TIE_ORDER: &str = "id,type";

/// The option that keeps a read to the broker's own entities. A query without it is forwarded to the
/// context providers registered with the broker, whose answers are neither filtered nor ordered
/// (Orion's API specification, Orion 4.7.0, "List Entities"). A broker older than Orion 3.1.0 does
/// not know it.
const OPTIONS: &str = "skipForwarding";

/// A parameter a selection leads a request with, named as the broker reads it.
#[derive(Debug, Clone, Copy, IntoStaticStr)]
#[strum(serialize_all = "camelCase")]
enum SelectionParameter {
    /// The selected types, joined by commas.
    Type,
    /// The pattern an entity's id matches.
    IdPattern,
    /// The selection's expression, followed by the read's own statements.
    Q,
}

/// The request for one page of a read of the entities `selection` asks for under `root`, within
/// `span`, at `position`, of at most `page_size` entities, kept to the broker's own entities as
/// `guard` says.
///
/// The parameters are always written in one order: `type`, the selected types; `idPattern`; `q`, the
/// selection's expression followed by the seek statement and the statement that ends `span`; each of
/// the three left out when it would be empty; `attrs`, every builtin attribute beside every other
/// attribute; `metadata`; `orderBy`, the key of `span`, then the id and the type; `limit`; `offset`,
/// left out when it is zero; and `options`, left out under
/// [`ForwardingGuard::NoRegistrations`], so a request without it is the same text without
/// `&options=skipForwarding` at its end. The query is written as it is sent:
/// the values of `type`, `idPattern` and `q` are percent-encoded as NGSI-v2 query values, and the
/// commas and `*` of the lists are kept, as the broker reads them. The service paths of `selection`
/// are not a parameter: a read sends them as a header.
#[must_use]
pub fn entities_request(root: &ApiRoot, selection: &Selection, span: &ReadSpan, position: &PagePosition, page_size: PageSize, guard: ForwardingGuard) -> Url {
    let types = selection.types().map(|types| parameter(SelectionParameter::Type, &types.parameter_value()));
    let pattern = selection.id_pattern().map(|pattern| parameter(SelectionParameter::IdPattern, pattern.as_str()));
    let statements = query_statements(selection.q(), span, position.seek()).map(|statements| parameter(SelectionParameter::Q, &statements));
    let selected = [types, pattern, statements].into_iter().flatten().collect::<String>();
    let attributes = BuiltinAttribute::iter().map(BuiltinAttribute::name).collect::<Vec<_>>().join(",");
    let offset = match position.offset() {
        0 => String::new(),
        offset => format!("&offset={offset}"),
    };
    let options = match guard {
        ForwardingGuard::SkipForwarding => format!("&options={OPTIONS}"),
        ForwardingGuard::NoRegistrations => String::new(),
    };
    BrokerResource::Entities.request(
        root,
        &format!(
            "{selected}attrs={attributes},*&metadata={METADATA}&orderBy={},{TIE_ORDER}&limit={page_size}{offset}{options}",
            span.key().builtin()
        ),
    )
}

/// The query parameter `name` of the value `value`, percent-encoded as an NGSI-v2 query value, and
/// the `&` that ends it.
fn parameter(name: SelectionParameter, value: &str) -> String {
    let name: &'static str = name.into();
    format!("{name}={}&", query_value(value, NGSI_V2_QUERY_VALUE))
}

#[cfg(test)]
mod tests {
    use crate::{
        api_root::ApiRoot,
        entity::broker_instant::BrokerInstant,
        paging::page_position::PagePosition,
        request::{entities_request::entities_request, forwarding_guard::ForwardingGuard, read_span::ReadSpan},
        selection::read_selection::Selection,
        settings::{ngsi_v2_settings::NgsiV2Settings, page_size::PageSize},
        test_times::modified,
    };
    use pretty_assertions::assert_eq;
    use url::Url;

    /// The parameters every request of a read carries after its selection.
    const TAIL: &str = "attrs=dateCreated,dateModified,dateExpires,servicePath,*&metadata=dateCreated,dateModified,*";

    fn root() -> ApiRoot {
        ApiRoot::try_from(Url::parse("https://h.example/v2").unwrap()).unwrap()
    }

    /// The selection of the settings `settings`, without collections.
    fn selecting(settings: &str) -> Selection {
        Selection::of_input(&serde_json::from_str::<NgsiV2Settings>(settings).unwrap(), [])
    }

    /// The selection of everything.
    fn everything() -> Selection {
        selecting("{}")
    }

    /// The selection of the types `AirQualityObserved` and `Device`, the pattern `^Madrid-.*` and the
    /// expression `status==active`.
    fn madrid_stations() -> Selection {
        selecting(r#"{"types": ["AirQualityObserved", "Device"], "idPattern": "^Madrid-.*", "q": "status==active"}"#)
    }

    /// The request under `https://h.example/v2` for the page of `selection` at `position` of at most
    /// `page_size` entities, sent with `options=skipForwarding`.
    fn guarded(selection: &Selection, position: &PagePosition, page_size: PageSize) -> Url {
        entities_request(&root(), selection, &ReadSpan::Created, position, page_size, ForwardingGuard::SkipForwarding)
    }

    fn seek(text: &str, offset: u64) -> PagePosition {
        PagePosition::new(Some(BrokerInstant::try_from(text).unwrap()), offset)
    }

    #[test]
    fn the_first_request_of_a_current_read_is_built_exactly() {
        let request = guarded(&everything(), &PagePosition::default(), PageSize::default());

        assert_eq!(
            request.as_str(),
            format!("https://h.example/v2/entities?{TAIL}&orderBy=dateCreated,id,type&limit=1000&options=skipForwarding")
        );
    }

    #[test]
    fn a_selection_leads_the_query() {
        let request = guarded(&madrid_stations(), &PagePosition::default(), PageSize::default());

        assert_eq!(
            request.as_str(),
            format!(
                "https://h.example/v2/entities?type=AirQualityObserved,Device&idPattern=%5EMadrid-.*&q=status%3D%3Dactive&{TAIL}&orderBy=dateCreated,id,type&limit=1000&options=skipForwarding"
            )
        );
    }

    #[test]
    fn a_seek_statement_follows_the_inputs_expression() {
        let request = guarded(&madrid_stations(), &seek("2026-11-02T08:00:01.000Z", 0), PageSize::default());

        assert!(
            request.as_str().contains(&format!(
                "&idPattern=%5EMadrid-.*&q=status%3D%3Dactive%3BdateCreated%3E%3D2026-11-02T08:00:01.000Z&{TAIL}&"
            )),
            "{request}"
        );
    }

    #[test]
    fn each_part_of_a_selection_is_left_out_when_empty() {
        let only_types = guarded(&selecting(r#"{"types": ["Device"]}"#), &PagePosition::default(), PageSize::default());
        let only_pattern = guarded(&selecting(r#"{"idPattern": "^d-"}"#), &PagePosition::default(), PageSize::default());
        let only_expression = guarded(&selecting(r#"{"q": "a==1"}"#), &PagePosition::default(), PageSize::default());

        assert!(
            only_types.as_str().starts_with(&format!("https://h.example/v2/entities?type=Device&{TAIL}&")),
            "{only_types}"
        );
        assert!(
            only_pattern
                .as_str()
                .starts_with(&format!("https://h.example/v2/entities?idPattern=%5Ed-&{TAIL}&")),
            "{only_pattern}"
        );
        assert!(
            only_expression
                .as_str()
                .starts_with(&format!("https://h.example/v2/entities?q=a%3D%3D1&{TAIL}&")),
            "{only_expression}"
        );
    }

    #[test]
    fn the_characters_a_type_may_hold_are_encoded_but_its_commas_are_kept() {
        let request = guarded(&selecting(r#"{"types": ["a+b", "c%d"]}"#), &PagePosition::default(), PageSize::default());

        assert!(request.as_str().contains("?type=a%2Bb,c%25d&"), "{request}");
    }

    #[test]
    fn a_seeking_request_begins_with_its_encoded_statement() {
        let request = guarded(&everything(), &seek("2026-11-02T08:00:01.000Z", 0), PageSize::default());

        assert!(
            request
                .as_str()
                .starts_with(&format!("https://h.example/v2/entities?q=dateCreated%3E%3D2026-11-02T08:00:01.000Z&{TAIL}")),
            "{request}"
        );
    }

    #[test]
    fn an_offset_sits_between_limit_and_options() {
        let request = guarded(&everything(), &seek("2026-11-02T08:00:01.000Z", 4), PageSize::try_from(2).unwrap());

        assert!(request.as_str().ends_with("&limit=2&offset=4&options=skipForwarding"), "{request}");
    }

    #[test]
    fn a_zero_offset_is_left_out() {
        let request = guarded(&everything(), &seek("2026-11-02T08:00:01.000Z", 0), PageSize::try_from(2).unwrap());

        assert!(request.as_str().ends_with("&limit=2&options=skipForwarding"), "{request}");
        assert!(!request.as_str().contains("offset"), "{request}");
    }

    #[test]
    fn an_offset_without_a_seek_has_no_statement() {
        let request = guarded(&everything(), &PagePosition::new(None, 2), PageSize::try_from(2).unwrap());

        assert_eq!(
            request.as_str(),
            format!("https://h.example/v2/entities?{TAIL}&orderBy=dateCreated,id,type&limit=2&offset=2&options=skipForwarding")
        );
    }

    #[test]
    fn the_seek_instant_is_echoed_as_the_broker_wrote_it() {
        let request = guarded(&everything(), &seek("2026-11-02T08:00:01.00Z", 0), PageSize::default());

        assert!(request.as_str().contains("q=dateCreated%3E%3D2026-11-02T08:00:01.00Z&"), "{request}");
    }

    #[test]
    fn a_request_is_built_under_a_root_with_a_path_before_its_version() {
        let root = ApiRoot::try_from(Url::parse("https://city.example.org/orion/v2/").unwrap()).unwrap();

        let request = entities_request(
            &root,
            &everything(),
            &ReadSpan::Created,
            &PagePosition::default(),
            PageSize::default(),
            ForwardingGuard::SkipForwarding,
        );

        assert!(request.as_str().starts_with("https://city.example.org/orion/v2/entities?attrs="), "{request}");
    }

    #[test]
    fn a_request_reads_back_as_the_text_it_was_written_as() {
        for selection in [everything(), madrid_stations()] {
            let request = guarded(&selection, &seek("2026-11-02T08:00:01.000Z", 4), PageSize::try_from(2).unwrap());

            assert_eq!(Url::parse(request.as_str()).unwrap().as_str(), request.as_str());
        }
    }

    #[test]
    fn a_request_without_registrations_is_the_guarded_one_without_its_option() {
        let positions = [
            PagePosition::default(),
            PagePosition::new(None, 2),
            seek("2026-11-02T08:00:01.000Z", 0),
            seek("2026-11-02T08:00:01.000Z", 4),
        ];
        for selection in [everything(), madrid_stations()] {
            for position in &positions {
                let with_option = guarded(&selection, position, PageSize::try_from(2).unwrap());

                let unguarded = entities_request(
                    &root(),
                    &selection,
                    &ReadSpan::Created,
                    position,
                    PageSize::try_from(2).unwrap(),
                    ForwardingGuard::NoRegistrations,
                );

                assert_eq!(Some(unguarded.as_str()), with_option.as_str().strip_suffix("&options=skipForwarding"));
            }
        }
    }

    #[test]
    fn the_first_request_without_registrations_is_built_exactly() {
        let request = entities_request(
            &root(),
            &everything(),
            &ReadSpan::Created,
            &PagePosition::default(),
            PageSize::default(),
            ForwardingGuard::NoRegistrations,
        );

        assert_eq!(
            request.as_str(),
            format!("https://h.example/v2/entities?{TAIL}&orderBy=dateCreated,id,type&limit=1000")
        );
    }

    /// The first request under `https://h.example/v2` of an incremental read of `selection` within
    /// `span`, sent with `options=skipForwarding`.
    fn first_incremental(selection: &Selection, span: &ReadSpan) -> Url {
        entities_request(
            &root(),
            selection,
            span,
            &span.first_position(),
            PageSize::default(),
            ForwardingGuard::SkipForwarding,
        )
    }

    #[test]
    fn an_incremental_request_is_bounded_exactly() {
        let span = modified(Some("2026-12-02T09:57:10Z"));

        assert_eq!(
            first_incremental(&everything(), &span).as_str(),
            format!(
                "https://h.example/v2/entities?q=dateModified%3E%3D2026-12-02T09:57:10Z%3BdateModified%3C2026-12-02T10:00:00Z&{TAIL}&orderBy=dateModified,id,type&limit=1000&options=skipForwarding"
            )
        );
    }

    #[test]
    fn an_incremental_request_without_a_start_has_only_its_end() {
        let request = first_incremental(&everything(), &modified(None));

        assert!(
            request.as_str().starts_with(&format!(
                "https://h.example/v2/entities?q=dateModified%3C2026-12-02T10:00:00Z&{TAIL}&orderBy=dateModified,id,type&"
            )),
            "{request}"
        );
    }

    #[test]
    fn a_seek_replaces_the_start_of_an_incremental_request() {
        let position = PagePosition::new(Some(BrokerInstant::try_from("2026-12-02T09:58:10.004Z").unwrap()), 0);

        let request = entities_request(
            &root(),
            &everything(),
            &modified(Some("2026-12-02T09:57:10Z")),
            &position,
            PageSize::default(),
            ForwardingGuard::SkipForwarding,
        );

        assert!(
            request
                .as_str()
                .contains("?q=dateModified%3E%3D2026-12-02T09:58:10.004Z%3BdateModified%3C2026-12-02T10:00:00Z&"),
            "{request}"
        );
    }

    #[test]
    fn the_inputs_expression_leads_the_bounds_of_an_incremental_read() {
        let request = first_incremental(&selecting(r#"{"q": "status==active"}"#), &modified(Some("2026-12-02T09:57:10Z")));

        assert!(
            request
                .as_str()
                .contains("?q=status%3D%3Dactive%3BdateModified%3E%3D2026-12-02T09:57:10Z%3BdateModified%3C2026-12-02T10:00:00Z&"),
            "{request}"
        );
    }
}
