use crate::{
    build_info::default_user_agent,
    cli::{ngsi_v2::TypesArgs, validation_error::CliValidationError},
    error::Result,
};
use cassiopeia_cli::error::CliError;
use cassiopeia_collector::{downloader::Downloader, ngsi_v2::types_listing::list_types};
use cassiopeia_ngsi_v2::{
    broker::NgsiV2Broker,
    settings::ngsi_v2_settings::NgsiV2Settings,
    tenancy::{service_paths::ServicePaths, tenancy_header::TenancyHeader},
    types_listing::listed_type::ListedType,
};
use std::sync::atomic::AtomicBool;

/// Runs `ngsi-v2 types`: lists the entity types the broker `args` names holds, in the tenant and the
/// service paths it names, with the run's `User-Agent` and the `--input-header` values on every
/// request, and every other setting at a run's default. The listing ends before its next request
/// once `shutdown` is raised.
///
/// # Errors
///
/// Returns [`CliValidationError::TenancyInInputHeaders`] when an `--input-header` names
/// `Fiware-Service` or `Fiware-ServicePath`, which the command sends from `--tenant` and
/// `--service-path`, [`CliValidationError::ServicePaths`] for service paths one request cannot name,
/// and [`CliError::RemoteRead`] for every failure a run's read of the broker fails with.
pub fn list_broker_types(args: &TypesArgs, shutdown: &'static AtomicBool) -> Result<Vec<ListedType>> {
    let headers = args.headers.request_headers();
    if let Some(header) = headers.iter().find_map(|header| TenancyHeader::named(header.name().as_str())) {
        return Err(CliValidationError::TenancyInInputHeaders { header }.into());
    }
    let service_paths = match args.service_paths.as_slice() {
        [] => None,
        // The set owns its paths, while the parsed command line keeps its own.
        paths => Some(ServicePaths::try_from(paths.to_vec()).map_err(CliValidationError::ServicePaths)?),
    };
    // The settings own the tenant and the broker its root, while the parsed command line keeps its own.
    let settings = NgsiV2Settings::builder().tenant(args.tenant.clone()).service_paths(service_paths).build();
    let broker = NgsiV2Broker::new(args.root.clone(), settings);
    let downloader = Downloader::new(default_user_agent(), headers, shutdown);
    Ok(list_types(&broker, downloader, shutdown).map_err(CliError::from)?)
}

#[cfg(test)]
mod tests {
    use crate::{
        cli::{ngsi_v2::test_types_command::types_args, validation_error::CliValidationError},
        error::Error,
        ngsi_v2_types_setup::list_broker_types,
    };
    use cassiopeia_cli::ngsi_v2_types_table::render_types;
    use cassiopeia_ngsi_v2::{
        tenancy::{service_paths::ServicePathsError, tenancy_header::TenancyHeader},
        types_listing::listed_type::ListedType,
    };
    use mockito::{Matcher, Mock, ServerGuard};
    use pretty_assertions::assert_eq;
    use std::sync::atomic::AtomicBool;

    /// A shutdown flag that is never raised, so every listing runs to its end.
    static RUNNING: AtomicBool = AtomicBool::new(false);

    /// The path and query of the first request of a listing with the default page size.
    const FIRST_PAGE: &str = "/v2/types?limit=1000";

    /// Lists the types the broker `server` serves under `/v2`, with `options` after the API root.
    fn listing(server: &ServerGuard, options: &[&str]) -> Result<Vec<ListedType>, Error> {
        let root = format!("{}/v2", server.url());
        list_broker_types(&types_args(&[&[root.as_str()], options].concat()), &RUNNING)
    }

    /// Lists the types the broker `server` serves under `/v2`, with `options` after the API root, as
    /// the table the command prints.
    fn printed(server: &ServerGuard, options: &[&str]) -> String {
        render_types(&listing(server, options).unwrap())
    }

    /// The error the command refuses `options` with, against a broker that is sent no request.
    fn refusal(options: &[&str]) -> Error {
        let mut server = mockito::Server::new();
        let untouched = server.mock("GET", Matcher::Any).expect(0).create();

        let error = listing(&server, options).unwrap_err();

        untouched.assert();
        error
    }

    /// Answers [`FIRST_PAGE`] once with `types`, as a broker writes them.
    fn serve_types(server: &mut ServerGuard, types: &str) -> Mock {
        server.mock("GET", FIRST_PAGE).with_body(types).expect(1).create()
    }

    #[test]
    fn types_lists_one_row_per_type_and_attribute() {
        let mut server = mockito::Server::new();
        let page = serve_types(
            &mut server,
            r#"[{"type":"Device","attrs":{"name":{"types":["Text"]},"batteryLevel":{"types":["Number"]}},"count":2},{"type":"AirQualityObserved","attrs":{"location":{"types":["geo:json","geo:point"]}},"count":2}]"#,
        );

        let table = printed(&server, &[]);

        page.assert();
        assert_eq!(
            table,
            "type                entities  attribute     attribute types\n\
             AirQualityObserved  2         location      geo:json, geo:point\n\
             Device              2         batteryLevel  Number\n\
             Device              2         name          Text"
        );
    }

    #[test]
    fn a_type_without_attributes_is_one_row() {
        let mut server = mockito::Server::new();
        serve_types(&mut server, r#"[{"type":"Marker","attrs":{},"count":1}]"#);

        let table = printed(&server, &[]);

        assert_eq!(table.lines().skip(1).collect::<Vec<_>>(), ["Marker  1         -          -"]);
    }

    #[test]
    fn types_sends_tenancy_and_input_headers() {
        let mut server = mockito::Server::new();
        let page = server
            .mock("GET", FIRST_PAGE)
            .match_header("fiware-service", "smartcity")
            .match_header("fiware-servicepath", "/Madrid/#")
            .match_header("x-auth-token", "t")
            .with_body("[]")
            .expect(1)
            .create();

        printed(
            &server,
            &["--tenant", "smartcity", "--service-path", "/Madrid/#", "--input-header", "X-Auth-Token: t"],
        );

        page.assert();
    }

    #[test]
    fn a_tenancy_header_given_as_an_input_header_is_refused_naming_its_flag() {
        for (header, named, flag) in [
            ("Fiware-Service: smartcity", TenancyHeader::FiwareService, "--tenant"),
            ("fiware-servicepath: /Madrid", TenancyHeader::FiwareServicePath, "--service-path"),
        ] {
            let error = refusal(&["--input-header", header]);

            assert!(
                matches!(&error, Error::CliValidation(CliValidationError::TenancyInInputHeaders { header }) if *header == named),
                "{error:?}"
            );
            assert_eq!(
                error.to_string(),
                format!(
                    "--input-header names '{}', which the command sends from {flag}: give it with {flag}",
                    named.name()
                )
            );
        }
    }

    #[test]
    fn service_paths_one_request_cannot_name_are_refused() {
        let paths: Vec<String> = (0..11).map(|path| format!("/P{path}")).collect();
        let too_many: Vec<&str> = paths.iter().flat_map(|path| ["--service-path", path.as_str()]).collect();
        for (options, why) in [
            (too_many, ServicePathsError::Count { count: 11 }.to_string()),
            (
                vec!["--service-path", "/A", "--service-path", "/A"],
                "the service path '/A' is named twice".to_owned(),
            ),
        ] {
            let error = refusal(&options);

            assert!(
                matches!(&error, Error::CliValidation(CliValidationError::ServicePaths(reason)) if reason.to_string() == why),
                "{error:?}"
            );
        }
    }
}
