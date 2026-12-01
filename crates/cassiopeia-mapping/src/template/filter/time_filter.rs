//! The filters that read a value as a time: `as_datetime`, `as_date` and `as_time`.

use crate::{
    conversion::{property_conversion::PropertyConversion, value_reading::ValueReading},
    reading::value_refusal::ValueRefusal,
    template::{filter::reading::read_as, reading_log, registrar::Registrar, render_zone::input_zone},
};
use cassiopeia_ngsi_ld::value::{
    omitted_nulls::OmittedNulls,
    time_format::TimeFormat,
    time_reading::TimeReading,
    types::{TemporalValueType, Value as NgsiValue},
};
use cassiopeia_time_zone::iana_time_zone::IanaTimeZone;
use serde_json::Value as JsonValue;
use strum::{Display, EnumIter, EnumString, IntoEnumIterator, IntoStaticStr};
use tera::{Error, Kwargs, State, TeraResult, Value};

/// The argument naming the format a time is written in, in strftime syntax.
pub(crate) const FORMAT: &str = "format";

/// The argument naming the IANA time zone a time written without one is in.
pub(crate) const TIMEZONE: &str = "timezone";

/// A filter reading its value as one of the time value data types of ETSI GS CIM 009 v1.9.1 clause
/// 4.6.3, as a value declared that type reads it, and writing it in the form the clause gives.
///
/// Each joins the reading filters, such as `as_number`: it treats a null and blank text as no value,
/// reads an array item by item, and refuses what does not read as a time the way the declaration
/// would. A call may state the `format` the time is written in, the only one then tried, and, for a
/// type that names an instant, the `timezone` a time written without one is in; without it, the zone
/// the record's input states is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Display, EnumIter, EnumString, IntoStaticStr)]
// A filter is named in the snake_case every Tera filter name uses.
#[strum(serialize_all = "snake_case")]
pub enum TimeFilter {
    /// `as_datetime`: a `DateTime` in UTC, such as `2026-11-06T21:30:00Z`.
    AsDatetime,
    /// `as_date`: a `Date`, such as `2026-11-06`.
    AsDate,
    /// `as_time`: a `Time` in UTC, such as `21:30:00Z`.
    AsTime,
}

impl TimeFilter {
    /// The time value data type the filter reads its value as.
    #[must_use]
    pub const fn kind(self) -> TemporalValueType {
        match self {
            TimeFilter::AsDatetime => TemporalValueType::DateTime,
            TimeFilter::AsDate => TemporalValueType::Date,
            TimeFilter::AsTime => TemporalValueType::Time,
        }
    }

    /// The filter reading a value as the time value data type `kind`.
    #[must_use]
    pub const fn reading(kind: TemporalValueType) -> TimeFilter {
        match kind {
            TemporalValueType::DateTime => TimeFilter::AsDatetime,
            TemporalValueType::Date => TimeFilter::AsDate,
            TemporalValueType::Time => TimeFilter::AsTime,
        }
    }

    /// The arguments the filter takes: a `format` each, and a `timezone` each but `as_date`, since a
    /// calendar day is the day a time is written on whatever its zone.
    pub(crate) const fn arguments(self) -> &'static [&'static str] {
        match self {
            TimeFilter::AsDatetime | TimeFilter::AsTime => &[FORMAT, TIMEZONE],
            TimeFilter::AsDate => &[FORMAT],
        }
    }

    /// Applies this filter to a value inside a template Tera renders, writing the nulls it leaves
    /// out, and a value it refuses, into the reading log of the render (see [`reading_log`]).
    ///
    /// A `format` or `timezone` read from the record that is no format or no zone makes the value
    /// unreadable; one the template writes as a literal is checked when the mapping loads.
    ///
    /// # Errors
    /// Returns Tera's error for an argument the filter does not take, or one that is not text, and
    /// for a value it refuses.
    fn apply_in_engine(self, value: &Value, kwargs: &Kwargs) -> TeraResult<Value> {
        if let Some((name, _)) = kwargs
            .iter()
            .find(|(name, _)| !name.as_str().is_some_and(|name| self.arguments().contains(&name)))
        {
            return Err(Error::message(format!("`{self}` takes no argument `{name}`")));
        }
        let read = serde_json::to_value(value).map_err(|error| Error::message(format!("`{self}` cannot read the {} value: {error}", value.name())))?;
        let format = kwargs.get::<&str>(FORMAT)?.map(TimeFormat::try_from).transpose();
        let zone = kwargs.get::<&str>(TIMEZONE)?.map(IanaTimeZone::named).transpose();
        let (Ok(format), Ok(zone)) = (format, zone) else {
            return self.refused_without_reading(read);
        };
        let input_zone = input_zone();
        let reading = TimeReading {
            format: format.as_ref(),
            zone: zone.as_ref().map(IanaTimeZone::zone).or(input_zone.as_ref()),
        };
        let mut omitted = OmittedNulls::default();
        let applied = read_as(PropertyConversion::One(ValueReading::Temporal(self.kind())), read, reading, &mut omitted);
        reading_log::count(omitted);

        match applied {
            Ok(json) => Value::try_from_serializable(&json),
            Err(refusal) => self.refused(refusal),
        }
    }

    /// The outcome for `read` when the call states a format or zone that is none: no value when it
    /// carries none, and otherwise the refusal of the value, which no reading can read.
    ///
    /// # Errors
    /// Returns Tera's error for a value the filter refuses.
    fn refused_without_reading(self, read: JsonValue) -> TeraResult<Value> {
        let quoted = NgsiValue::from_json(read, &mut OmittedNulls::default()).and_then(|value| value.reported_text().map(Box::from));
        match quoted {
            Some(text) => self.refused(ValueRefusal::UnreadableTimestamp { text }),
            None => Ok(Value::none()),
        }
    }

    /// Fails the render over `refusal`, writing it into the reading log of the render.
    ///
    /// # Errors
    /// Always returns Tera's error naming the refusal.
    fn refused(self, refusal: ValueRefusal) -> TeraResult<Value> {
        let message = format!("`{self}` could not read the value it was given: {refusal}");
        reading_log::refuse(refusal);
        Err(Error::message(message))
    }
}

/// Registers every [`TimeFilter`] on a Tera engine under its name.
pub fn register(registrar: &mut Registrar) {
    for filter in TimeFilter::iter() {
        registrar.filter(filter.into(), move |value: &Value, kwargs: Kwargs, _state: &State| -> TeraResult<Value> {
            filter.apply_in_engine(value, &kwargs)
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        reading::value_refusal::ValueRefusal,
        template::{
            filter::time_filter::{TimeFilter, register},
            reading_log::during,
            registrar::Registrar,
            render_zone::rendering_in,
        },
    };
    use cassiopeia_ngsi_ld::value::types::TemporalValueType;
    use jiff::tz;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use strum::IntoEnumIterator;
    use tera::{Context, Value};

    /// Renders `template` with `t` and `zone` bound to `t` and `zone`.
    fn rendered(template: &str, t: &Value, zone: &str) -> Result<String, String> {
        let mut registrar = Registrar::with_engine_builtins();
        register(&mut registrar);
        let (mut tera, _) = registrar.finish();
        tera.add_raw_template("t", template).unwrap();
        let mut context = Context::new();
        context.insert_value("t", t.clone());
        context.insert("zone", zone);

        tera.render("t", &context).map_err(|error| error.to_string())
    }

    /// Renders `template` over `t`, expecting it to render.
    fn render(template: &str, t: &str) -> String {
        rendered(template, &Value::from(t), "").unwrap()
    }

    /// The Vienna air-quality table's call.
    const TABLE: &str = "{{ t | as_datetime(format='%d.%m.%Y, %H:%M', timezone='Europe/Vienna') }}";

    #[test]
    fn each_filter_is_named_for_the_data_type_it_reads() {
        assert_eq!(
            TimeFilter::iter().map(|filter| (filter.to_string(), filter.kind())).collect::<Vec<_>>(),
            [
                ("as_datetime".to_owned(), TemporalValueType::DateTime),
                ("as_date".to_owned(), TemporalValueType::Date),
                ("as_time".to_owned(), TemporalValueType::Time),
            ]
        );
    }

    #[test]
    fn each_data_type_is_read_by_the_filter_that_reads_it() {
        for filter in TimeFilter::iter() {
            assert_eq!(TimeFilter::reading(filter.kind()), filter);
        }
    }

    #[test]
    fn a_local_time_in_a_stated_format_and_zone_is_written_in_utc() {
        for (t, utc) in [
            ("06.11.2026, 22:30", "2026-11-06T21:30:00Z"),
            ("06.07.2026, 22:30", "2026-07-06T20:30:00Z"),
            ("06.11.2026, 24:00", "2026-11-06T23:00:00Z"),
            ("25.10.2026, 02:30", "2026-10-25T00:30:00Z"),
            ("29.03.2026, 02:30", "2026-03-29T01:30:00Z"),
        ] {
            assert_eq!(render(TABLE, t), utc, "{t}");
        }
    }

    #[test]
    fn without_arguments_each_filter_reads_every_spelling_its_reader_reads() {
        assert_eq!(render("{{ t | as_datetime }}", "2026-11-06 22:30:00"), "2026-11-06T22:30:00Z");
        assert_eq!(render("{{ t | as_date }}", "06/11/2026"), "2026-11-06");
        assert_eq!(render("{{ t | as_time }}", "2026-11-06T22:30:00+01:00"), "21:30:00Z");
    }

    #[test]
    fn a_zone_alone_reads_a_local_time_and_keeps_an_offset_a_time_carries() {
        let zoned = "{{ t | as_datetime(timezone='Europe/Vienna') }}";

        assert_eq!(render(zoned, "2026-11-06 22:30:00"), "2026-11-06T21:30:00Z");
        assert_eq!(render(zoned, "2026-11-06T22:30"), "2026-11-06T21:30:00Z");
        assert_eq!(render(zoned, "2026-11-06T22:30:00+00:00"), "2026-11-06T22:30:00Z");
    }

    #[test]
    fn a_time_reads_a_zone_only_when_it_holds_a_date() {
        assert!(rendered("{{ t | as_time(format='%H:%M', timezone='Europe/Vienna') }}", &Value::from("22:30"), "").is_err());
        assert_eq!(render("{{ t | as_time(timezone='Europe/Vienna') }}", "2026-11-06 22:30:00"), "21:30:00Z");
        assert_eq!(render("{{ t | as_time(format='%H:%M') }}", "22:30"), "22:30:00Z");
    }

    #[test]
    fn a_date_reads_in_a_stated_format() {
        assert_eq!(render("{{ t | as_date(format='%d.%m.%Y') }}", "06.11.2026"), "2026-11-06");
    }

    #[test]
    fn the_input_zone_reads_a_time_a_call_states_no_zone_for() {
        let vienna = tz::db().get("Europe/Vienna").unwrap();
        let read = |template: &str| rendering_in(Some(&vienna), || rendered(template, &Value::from("2026-11-06 22:30:00"), "").unwrap());

        assert_eq!(read("{{ t | as_datetime }}"), "2026-11-06T21:30:00Z");
        assert_eq!(read("{{ t | as_datetime(timezone='UTC') }}"), "2026-11-06T22:30:00Z");
    }

    #[test]
    fn a_value_that_does_not_read_fails_the_render_and_is_logged() {
        for t in ["06.11.2026, 24:30", "2026-11-06 22:30"] {
            let (rendered, log) = during(|| rendered(TABLE, &Value::from(t), ""));

            assert!(rendered.unwrap_err().contains("`as_datetime` could not read the value it was given"), "{t}");
            assert_eq!(log.refusal, Some(ValueRefusal::UnreadableTimestamp { text: Box::from(t) }), "{t}");
        }
    }

    #[test]
    fn a_zone_or_format_read_from_the_record_that_is_none_makes_the_value_unreadable() {
        let (zoned, zone_log) = during(|| rendered("{{ t | as_datetime(timezone=zone) }}", &Value::from("2026-11-06 22:30"), "Europe/Wien"));
        let (formatted, format_log) = during(|| rendered("{{ t | as_datetime(format=zone) }}", &Value::from("2026-11-06 22:30"), "%K"));

        assert!(zoned.is_err());
        assert!(formatted.is_err());
        for log in [zone_log, format_log] {
            assert_eq!(
                log.refusal,
                Some(ValueRefusal::UnreadableTimestamp {
                    text: Box::from("2026-11-06 22:30")
                })
            );
        }
    }

    #[test]
    fn a_null_or_blank_value_is_no_value_and_an_array_is_read_item_by_item() {
        let nothing = |template: &str| format!("{{% if {template} %}}something{{% else %}}nothing{{% endif %}}");

        assert_eq!(rendered(&nothing("t | as_datetime"), &Value::none(), "").unwrap(), "nothing");
        assert_eq!(render(&nothing("t | as_datetime(timezone=zone)"), " "), "nothing");
        assert_eq!(
            rendered(
                "{{ t | as_date | join(sep=' ') }}",
                &Value::try_from_serializable(&json!(["2026-11-06", "", "07/11/2026"])).unwrap(),
                ""
            )
            .unwrap(),
            "2026-11-06 2026-11-07"
        );
    }

    #[test]
    fn an_argument_a_filter_does_not_take_fails_the_render() {
        let error = rendered("{{ t | as_date(timezone='Europe/Vienna') }}", &Value::from("2026-11-06"), "").unwrap_err();

        assert!(error.contains("`as_date` takes no argument `timezone`"), "{error}");
    }
}
