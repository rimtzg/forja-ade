use crate::provider::{AgentEvent, AgentProvider, ExecutionMode};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use uuid::Uuid;

/// Especificación de una sub-tarea delegada a un repositorio/worktree específico.
#[derive(Debug, Clone)]
pub struct SubtaskSpec {
    pub repository_id: String,
    pub worktree_path: PathBuf,
    pub task_prompt: String,
}

/// Resultado consolidado de una sub-tarea paralela.
#[derive(Debug, Clone)]
pub struct SubtaskOutcome {
    pub sub_agent_id: Uuid,
    pub repository_id: String,
    pub summary: String,
    pub success: bool,
}

/// Despachador de sub-agentes en paralelo sobre múltiples repositorios y worktrees.
pub struct OrchestratorDispatcher;

impl OrchestratorDispatcher {
    pub async fn dispatch_parallel_subtasks<P: AgentProvider + 'static>(
        provider: Arc<P>,
        subtasks: Vec<SubtaskSpec>,
        execution_mode: ExecutionMode,
        parent_event_tx: mpsc::Sender<AgentEvent>,
    ) -> anyhow::Result<Vec<SubtaskOutcome>> {
        let mut join_set = JoinSet::new();

        for spec in subtasks {
            let provider = Arc::clone(&provider);
            let parent_tx = parent_event_tx.clone();
            join_set.spawn(async move {
                let sub_agent_id = Uuid::new_v4();
                let _ = parent_tx
                    .send(AgentEvent::SubAgentSpawned {
                        sub_agent_id,
                        repository_id: spec.repository_id.clone(),
                        worktree_path: spec.worktree_path.clone(),
                        task: spec.task_prompt.clone(),
                    })
                    .await;

                let (sub_tx, mut sub_rx) = mpsc::channel::<AgentEvent>(64);
                let forward_tx = parent_tx.clone();
                let forward_handle = tokio::spawn(async move {
                    let mut final_summary: Option<String> = None;
                    let mut saw_error = false;
                    while let Some(ev) = sub_rx.recv().await {
                        match &ev {
                            AgentEvent::Completed { summary } => {
                                final_summary = Some(summary.clone());
                            }
                            AgentEvent::Error { fatal: true, .. } => {
                                saw_error = true;
                            }
                            _ => {}
                        }
                        let _ = forward_tx.send(ev).await;
                    }
                    (final_summary, saw_error)
                });

                let prompt = format!(
                    "[Repo: {} | Worktree: {}]\n{}",
                    spec.repository_id,
                    spec.worktree_path.display(),
                    spec.task_prompt
                );
                let run_res = provider.stream_prompt(&prompt, execution_mode, sub_tx).await;
                let (final_summary, saw_error) = forward_handle.await.unwrap_or((None, true));

                match run_res {
                    Ok(()) if !saw_error => SubtaskOutcome {
                        sub_agent_id,
                        repository_id: spec.repository_id,
                        summary: final_summary.unwrap_or_else(|| "Completado".into()),
                        success: true,
                    },
                    Ok(()) => SubtaskOutcome {
                        sub_agent_id,
                        repository_id: spec.repository_id,
                        summary: "Sub-agente reportó error fatal".into(),
                        success: false,
                    },
                    Err(err) => SubtaskOutcome {
                        sub_agent_id,
                        repository_id: spec.repository_id,
                        summary: format!("Error: {err}"),
                        success: false,
                    },
                }
            });
        }

        let mut outcomes = Vec::new();
        while let Some(res) = join_set.join_next().await {
            outcomes.push(res?);
        }
        Ok(outcomes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;

    struct MockAgentProvider;

    #[async_trait]
    impl AgentProvider for MockAgentProvider {
        async fn stream_prompt(
            &self,
            prompt: &str,
            _execution_mode: ExecutionMode,
            event_tx: mpsc::Sender<AgentEvent>,
        ) -> anyhow::Result<()> {
            event_tx
                .send(AgentEvent::ContentDelta {
                    text: format!("ok: {prompt}"),
                })
                .await?;
            event_tx
                .send(AgentEvent::Completed {
                    summary: "subtarea lista".into(),
                })
                .await?;
            Ok(())
        }
    }

    #[tokio::test]
    async fn dispatches_parallel_subtasks_across_repos() {
        let provider = Arc::new(MockAgentProvider);
        let (tx, mut rx) = mpsc::channel(64);
        let subtasks = vec![
            SubtaskSpec {
                repository_id: "backend".into(),
                worktree_path: PathBuf::from("/tmp/wt-backend"),
                task_prompt: "crear endpoint".into(),
            },
            SubtaskSpec {
                repository_id: "frontend".into(),
                worktree_path: PathBuf::from("/tmp/wt-frontend"),
                task_prompt: "conectar vista".into(),
            },
        ];

        let outcomes = OrchestratorDispatcher::dispatch_parallel_subtasks(
            provider,
            subtasks,
            ExecutionMode::PlanFirst,
            tx,
        )
        .await
        .unwrap();

        rx.close();
        assert_eq!(outcomes.len(), 2);
        assert!(outcomes.iter().all(|o| o.success));
    }
}
