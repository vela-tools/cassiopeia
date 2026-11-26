use crate::{
    config::TuiConfig,
    editor::printed_mapping::PrintedMapping,
    error::Result,
    notification::Notification,
    runner::TuiRunner,
    screen::wizard::{
        events::{WizardAction, WizardReducer},
        state::WizardState,
        step::WizardStep,
        ui::ui,
    },
    theme::Theme,
};
use cassiopeia_ngsi_ld::data_model::DataModel;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use serde_json::Value;
use std::{fmt::Display, time::Duration};

/// Configures and launches the mapping wizard.
///
/// `schema_provider` resolves a data model to its dereferenced JSON Schema, and `saver` writes a
/// finished mapping; both are closures so the TUI stays unaware of storage and fetching, and both
/// report failures through any [`Display`] error type of the caller's choosing.
pub struct WizardBuilder<P, S> {
    config: TuiConfig,
    models: Vec<DataModel>,
    schema_provider: P,
    saver: S,
}

impl<P, S> WizardBuilder<P, S> {
    /// Prepares the wizard over `models`, resolving schemas through `schema_provider` and writing
    /// the result through `saver`.
    pub const fn new(config: TuiConfig, models: Vec<DataModel>, schema_provider: P, saver: S) -> WizardBuilder<P, S> {
        WizardBuilder {
            config,
            models,
            schema_provider,
            saver,
        }
    }

    /// Runs the wizard until the user quits or a mapping is saved.
    ///
    /// # Errors
    /// Returns a [`TuiError`](crate::error::TuiError) when the terminal cannot be driven.
    pub fn run<PErr, SErr>(self) -> Result<()>
    where
        P: Fn(&DataModel) -> Result<Value, PErr>,
        PErr: Display,
        S: Fn(&PrintedMapping) -> Result<(), SErr>,
        SErr: Display,
    {
        let WizardBuilder {
            config,
            models,
            schema_provider,
            saver,
        } = self;
        let theme = *config.theme();
        let runner = TuiRunner::new(config);
        let mut state = WizardState::new(models);

        runner.run(|terminal, _| {
            loop {
                terminal.draw(|frame| ui(frame, &mut state, &theme))?;

                if event::poll(Duration::from_millis(50))?
                    && let Event::Key(key) = event::read()?
                    && key.kind == KeyEventKind::Press
                {
                    if key.code == KeyCode::Enter {
                        match state.step {
                            WizardStep::ModelSelection => select_model(&mut state, &schema_provider, theme),
                            WizardStep::SavePreview => save_preview(&mut state, &saver, theme),
                            WizardStep::DataModelNameInput | WizardStep::IdentityForm | WizardStep::AttributeList | WizardStep::AttributeEditor => {
                                WizardReducer::apply(&mut state, WizardAction::KeyPress(key, theme));
                            }
                        }
                    } else {
                        WizardReducer::apply(&mut state, WizardAction::KeyPress(key, theme));
                    }
                }

                if state.should_quit {
                    break;
                }
            }

            Ok(())
        })
    }
}

/// Opens the step after the highlighted model choice: naming a brand-new model, or the entity ID
/// step of a catalog model once `schema_provider` loads its schema.
fn select_model<P, PErr>(state: &mut WizardState, schema_provider: &P, theme: Theme)
where
    P: Fn(&DataModel) -> Result<Value, PErr>,
    PErr: Display,
{
    let Some(choice) = state.model_picker.selected_entry() else { return };
    match choice.existing() {
        None => {
            state.new_model_input.clear();
            state.step = WizardStep::DataModelNameInput;
        }
        Some(model) => {
            // The state owns the model it targets, apart from the picker listing it.
            let model = model.clone();
            match schema_provider(&model) {
                Ok(json) => {
                    state.load_schema(&json);
                    state.choose_model(model);
                }
                Err(error) => state.notification = Some(Notification::new(format!("Error: {error}"), theme.error, 60)),
            }
        }
    }
}

/// Writes the previewed mapping through `saver` and quits, or notifies why it was not written. A
/// preview showing why the mapping cannot be built writes nothing.
fn save_preview<S, SErr>(state: &mut WizardState, saver: &S, theme: Theme)
where
    S: Fn(&PrintedMapping) -> Result<(), SErr>,
    SErr: Display,
{
    match &state.preview {
        Some(Ok(printed)) => match saver(printed) {
            Ok(()) => state.should_quit = true,
            Err(error) => state.notification = Some(Notification::new(format!("Save Error: {error}"), theme.error, 60)),
        },
        Some(Err(_)) | None => {
            state.notification = Some(Notification::new("Error: fix the mapping before saving it".to_string(), theme.error, 60));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        editor::{conversion_error::ConversionError, printed_mapping::PrintedMapping},
        screen::wizard::{
            builder::{save_preview, select_model},
            state::WizardState,
            step::WizardStep,
        },
        theme::DARK,
    };
    use cassiopeia_ngsi_ld::data_model::DataModel;
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};
    use std::{cell::RefCell, convert::Infallible, path::PathBuf, str::FromStr};

    fn printed() -> PrintedMapping {
        PrintedMapping::new(PathBuf::from("WeatherObserved.json5"), "{\n}\n".to_owned())
    }

    #[test]
    fn saving_a_printed_preview_writes_it_through_the_saver_and_quits() {
        let mut state = WizardState::new(Vec::new());
        state.preview = Some(Ok(printed()));
        let saved = RefCell::new(Vec::new());

        save_preview(
            &mut state,
            &|mapping: &PrintedMapping| -> Result<(), Infallible> {
                saved.borrow_mut().push(mapping.clone());
                Ok(())
            },
            DARK,
        );

        assert_eq!(saved.into_inner(), [printed()]);
        assert!(state.should_quit);
    }

    #[test]
    fn a_preview_holding_an_error_never_calls_the_saver() {
        let mut state = WizardState::new(Vec::new());
        state.preview = Some(Err(ConversionError::NoModel));
        let calls = RefCell::new(0);

        save_preview(
            &mut state,
            &|_: &PrintedMapping| -> Result<(), Infallible> {
                *calls.borrow_mut() += 1;
                Ok(())
            },
            DARK,
        );

        assert_eq!(calls.into_inner(), 0);
        assert!(!state.should_quit);
        assert!(state.notification.is_some());
    }

    #[test]
    fn selecting_a_catalog_model_loads_its_schema_and_opens_the_prefilled_entity_id_step() {
        let mut state = WizardState::new(vec![DataModel::from_str("dataModel.Weather/WeatherObserved").unwrap()]);
        state.model_picker.move_down();

        select_model(
            &mut state,
            &|_: &DataModel| -> Result<Value, Infallible> { Ok(json!({"properties": {"temperature": {"type": "number"}}})) },
            DARK,
        );

        assert_eq!(state.step, WizardStep::IdentityForm);
        assert_eq!(state.identity_form.entity_id_template, "urn:ngsi-ld:WeatherObserved:{{ id }}");
        assert_eq!(state.root_attributes.len(), 1);
    }
}
