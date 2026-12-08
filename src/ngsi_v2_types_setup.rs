use crate::{
    cli::ngsi_v2::TypesArgs,
    error::Result,
    ngsi_v2_broker_setup::{CommandBroker, command_broker},
};
use cassiopeia_cli::error::CliError;
use cassiopeia_collector::ngsi_v2::{broker_requests::BrokerRequests, types_listing::list_types};
use cassiopeia_ngsi_v2::types_listing::listed_type::ListedType;
use std::sync::atomic::AtomicBool;

/// Runs `ngsi-v2 types`: lists the entity types the broker `args` names holds, in the tenant and the
/// service paths it names, with the run's `User-Agent` and the `--input-header` values on every
/// request, and every other setting at a run's default. The listing ends before its next request
/// once `shutdown` is raised.
///
/// # Errors
///
/// Returns every error [`command_broker`] returns for the flags, and [`CliError::RemoteRead`] for
/// every failure a run's read of the broker fails with.
pub fn list_broker_types(args: &TypesArgs, shutdown: &'static AtomicBool) -> Result<Vec<ListedType>> {
    // The broker owns its root, while the parsed command line keeps its own.
    let CommandBroker { broker, downloader } = command_broker(args.root.clone(), &args.broker, shutdown)?;
    Ok(list_types(&mut BrokerRequests::new(&broker, downloader, shutdown)).map_err(CliError::from)?)
}

#[cfg(test)]
mod tests {
    use crate::{
        cli::{ngsi_v2::test_types_command::types_args, validation_error::CliValidationError},
        error::Error,
        ngsi_v2_types_setup::list_broker_types,
        test_broker::{TYPES_FIRST_PAGE, api_root},
        test_shutdown::RUNNING,
    };
    use cassiopeia_cli::ngsi_v2_types_table::render_types;
    use cassiopeia_ngsi_v2::{
        tenancy::{service_paths::ServicePathsError, tenancy_header::TenancyHeader},
        types_listing::listed_type::ListedType,
    };
    use mockito::{Matcher, Mock, ServerGuard};
    use pretty_assertions::assert_eq;

    /// Lists the types the broker `server` serves under `/v2`, with `options` after the API root.
    fn listing(server: &ServerGuard, options: &[&str]) -> Result<Vec<ListedType>, Error> {
        let root = api_root(server);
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

    /// Answers [`TYPES_FIRST_PAGE`] once with `types`, as a broker writes them.
    fn serve_types(server: &mut ServerGuard, types: &str) -> Mock {
        server.mock("GET", TYPES_FIRST_PAGE).with_body(types).expect(1).create()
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
            .mock("GET", TYPES_FIRST_PAGE)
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
