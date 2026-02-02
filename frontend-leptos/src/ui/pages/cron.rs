//! Cron/Jobs Page - Schedule management

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use crate::ui::state::use_app_state;
use crate::ui::types::{CronJob, CronFormState};

#[component]
pub fn CronPage() -> impl IntoView {
    // Use simple signals
    let (jobs, set_jobs) = create_signal::<Vec<CronJob>>(Vec::new());
    let (is_loading, set_is_loading) = create_signal(false);
    let (error, set_error) = create_signal::<Option<String>>(None);
    let (show_form, set_show_form) = create_signal(false);
    let (form_state, set_form_state) = create_signal(CronFormState::default());
    let (editing_job_id, set_editing_job_id) = create_signal::<Option<String>>(None);

    // Fetch jobs on mount
    spawn_local(async move {
        set_is_loading.set(true);
        match use_app_state().api.get_cron_jobs().await {
            Ok(j) => set_jobs.set(j),
            Err(e) => set_error.set(Some(e)),
        }
        set_is_loading.set(false);
    });

    let handle_edit = move |job: CronJob| {
        set_editing_job_id.set(Some(job.id.clone()));
        set_form_state.set(CronFormState {
            agent_id: job.agent_id.clone(),
            cron_expr: job.cron_expr.clone(),
            description: job.description.clone(),
            enabled: job.enabled,
            channel: String::new(),
        });
        set_show_form.set(true);
    };

    // Capture values
    let jobs_list = jobs.get();
    let loading = is_loading.get();
    let error_msg = error.get();
    let show_form_val = show_form.get();
    let editing_id = editing_job_id.get();
    let form_val = form_state.get();
    let is_editing = editing_id.is_some();

    view! {
        <div class="cron-page">
            <div class="page-header">
                <h2>"Scheduled Jobs"</h2>
                <button on:click=move |_| {
                    set_editing_job_id.set(None);
                    set_form_state.set(CronFormState::default());
                    set_show_form.set(true);
                }>
                    "Add Job"
                </button>
            </div>

            {if loading {
                view! { <div class="loading">"Loading..."</div> }.into_any()
            } else if let Some(err) = error_msg {
                view! { <div class="error">{err}</div> }.into_any()
            } else {
                view! {
                    <div class="jobs-list">
                        {jobs_list.into_iter().map(|job| {
                            let job_id = job.id.clone();
                            let job_description = job.description.clone();
                            let job_cron_expr = job.cron_expr.clone();
                            let job_agent_id = job.agent_id.clone();
                            let job_enabled = job.enabled;
                            let job_last_run = job.last_run_at;
                            let job_next_run = job.next_run_at;
                            let job_last_error = job.last_error.clone();
                            view! {
                                <div class="job-item" class:disabled=!job_enabled>
                                    <div class="job-info">
                                        <h3>{job_description}</h3>
                                        <p>{"Schedule: "}{job_cron_expr}</p>
                                        <p>{"Agent: "}{job_agent_id}</p>
                                        {job_last_run.map(|ts| view! { <p>{"Last run: "}{(ts / 1000).to_string()}</p> })}
                                        {job_next_run.map(|ts| view! { <p>{"Next run: "}{(ts / 1000).to_string()}</p> })}
                                        {job_last_error.map(|err| view! { <p class="error">{"Error: "}{err}</p> })}
                                    </div>
                                    <div class="job-actions">
                                        <button on:click=move |_| {
                                            handle_edit(job.clone());
                                        }>
                                            "Edit"
                                        </button>
                                        <button on:click=move |_| {
                                            let id = job_id.clone();
                                            spawn_local(async move {
                                                let _ = use_app_state().api.delete_cron_job(&id).await;
                                                set_is_loading.set(true);
                                                if let Ok(j) = use_app_state().api.get_cron_jobs().await {
                                                    set_jobs.set(j);
                                                }
                                                set_is_loading.set(false);
                                            });
                                        }>
                                            "Delete"
                                        </button>
                                    </div>
                                </div>
                            }.into_any()
                        }).collect::<Vec<_>>()}
                    </div>
                }.into_any()
            }}

            {if show_form_val {
                view! {
                    <div class="modal-overlay" on:click=move |_| set_show_form.set(false)>
                        <div class="modal" on:click=move |e| e.stop_propagation()>
                            <h3>{if is_editing { "Edit Job" } else { "New Job" }}</h3>

                            <div class="form-group">
                                <label>"Description"</label>
                                <input
                                    type="text"
                                    value=form_val.description
                                    on:input=move |e| {
                                        set_form_state.update(|s| s.description = event_target_value(&e));
                                    }
                                />
                            </div>

                            <div class="form-group">
                                <label>"Cron Expression"</label>
                                <input
                                    type="text"
                                    value=form_val.cron_expr
                                    placeholder="* * * * *"
                                    on:input=move |e| {
                                        set_form_state.update(|s| s.cron_expr = event_target_value(&e));
                                    }
                                />
                            </div>

                            <div class="form-group">
                                <label>"Agent ID"</label>
                                <input
                                    type="text"
                                    value=form_val.agent_id
                                    on:input=move |e| {
                                        set_form_state.update(|s| s.agent_id = event_target_value(&e));
                                    }
                                />
                            </div>

                            <div class="form-group">
                                <label>
                                    <input
                                        type="checkbox"
                                        checked=form_val.enabled
                                        on:change=move |e| {
                                            set_form_state.update(|s| s.enabled = event_target_checked(&e));
                                        }
                                    />
                                    "Enabled"
                                </label>
                            </div>

                            <div class="form-actions">
                                <button on:click=move |_| set_show_form.set(false)>
                                    "Cancel"
                                </button>
                                <button on:click=move |_| {
                                    let job = form_state.get();
                                    spawn_local(async move {
                                        let _ = use_app_state().api.create_cron_job(&job).await;
                                        set_is_loading.set(true);
                                        if let Ok(j) = use_app_state().api.get_cron_jobs().await {
                                            set_jobs.set(j);
                                        }
                                        set_is_loading.set(false);
                                        set_show_form.set(false);
                                    });
                                }>
                                    "Save"
                                </button>
                            </div>
                        </div>
                    </div>
                }.into_any()
            } else {
                ().into_any()
            }}
        </div>
    }
}
