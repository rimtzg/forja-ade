use forja_storage::{TodoTaskRecord, TodoTopicRecord};
use gpui_kit::component::input::InputState;
use gpui_kit::{Entity, ScrollHandle, Subscription};
use std::collections::HashSet;

/// Calcula el porcentaje de progreso (0..=100) redondeado al entero más cercano.
pub fn topic_progress_percent(completed: usize, total: usize) -> u8 {
    if total == 0 {
        return 0;
    }
    ((completed.saturating_mul(100) + total / 2) / total).min(100) as u8
}

/// Calcula `(completadas, total, porcentaje)` para un tema contando únicamente tareas hoja
/// (subtareas y tareas principales sin subtareas), evitando doble conteo.
pub fn compute_topic_stats(tasks: &[TodoTask], topic_id: &str) -> (usize, usize, u8) {
    let parent_ids: HashSet<&str> = tasks
        .iter()
        .filter(|t| t.topic_id == topic_id)
        .filter_map(|t| t.parent_task_id.as_deref())
        .collect();

    let mut total = 0usize;
    let mut completed = 0usize;
    for task in tasks.iter().filter(|t| t.topic_id == topic_id) {
        if parent_ids.contains(task.id.as_str()) {
            continue;
        }
        total += 1;
        if task.completed {
            completed += 1;
        }
    }
    (completed, total, topic_progress_percent(completed, total))
}

/// Tema (nota) en memoria dentro de la vista TODO.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodoTopic {
    pub id: String,
    pub workspace_id: String,
    pub title: String,
    pub position: i64,
}

impl From<TodoTopicRecord> for TodoTopic {
    fn from(r: TodoTopicRecord) -> Self {
        Self {
            id: r.id,
            workspace_id: r.workspace_id,
            title: r.title,
            position: r.position,
        }
    }
}

impl TodoTopic {
    pub fn to_record(&self) -> TodoTopicRecord {
        TodoTopicRecord {
            id: self.id.clone(),
            workspace_id: self.workspace_id.clone(),
            title: self.title.clone(),
            position: self.position,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }
}

/// Tarea perteneciente a una nota TODO (puede tener subtareas mediante `parent_task_id`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodoTask {
    pub id: String,
    pub topic_id: String,
    pub parent_task_id: Option<String>,
    pub title: String,
    pub completed: bool,
    pub position: i64,
}

impl From<TodoTaskRecord> for TodoTask {
    fn from(r: TodoTaskRecord) -> Self {
        Self {
            id: r.id,
            topic_id: r.topic_id,
            parent_task_id: r.parent_task_id,
            title: r.title,
            completed: r.completed,
            position: r.position,
        }
    }
}

impl TodoTask {
    pub fn to_record(&self) -> TodoTaskRecord {
        TodoTaskRecord {
            id: self.id.clone(),
            topic_id: self.topic_id.clone(),
            parent_task_id: self.parent_task_id.clone(),
            title: self.title.clone(),
            completed: self.completed,
            position: self.position,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }
}

/// Estado local del panel TODO de dos columnas (notas a la izquierda, tareas a la derecha).
pub struct TodoPanelState {
    pub topics: Vec<TodoTopic>,
    pub tasks: Vec<TodoTask>,
    pub selected_topic_id: Option<String>,
    pub new_task_input: Entity<InputState>,
    pub adding_subtask_for: Option<String>,
    pub new_subtask_input: Entity<InputState>,
    pub collapsed_task_ids: HashSet<String>,
    pub editing_topic_id: Option<String>,
    pub edit_topic_input: Entity<InputState>,
    pub editing_task_id: Option<String>,
    pub edit_task_input: Entity<InputState>,
    pub topics_scroll: ScrollHandle,
    pub tasks_scroll: ScrollHandle,
    pub _subscriptions: Vec<Subscription>,
}

impl TodoPanelState {
    /// Devuelve `(completadas, total, porcentaje)` para el tema indicado usando tareas hoja.
    pub fn topic_stats(&self, topic_id: &str) -> (usize, usize, u8) {
        compute_topic_stats(&self.tasks, topic_id)
    }

    /// Devuelve el título de la primera tarea principal pendiente (o la primera principal si todas están completas).
    pub fn topic_preview(&self, topic_id: &str) -> Option<&str> {
        let first_incomplete = self
            .tasks
            .iter()
            .find(|t| t.topic_id == topic_id && t.parent_task_id.is_none() && !t.completed)
            .map(|t| t.title.as_str());
        first_incomplete.or_else(|| {
            self.tasks
                .iter()
                .find(|t| t.topic_id == topic_id && t.parent_task_id.is_none())
                .map(|t| t.title.as_str())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_percent_handles_empty_and_rounding() {
        assert_eq!(topic_progress_percent(0, 0), 0);
        assert_eq!(topic_progress_percent(0, 4), 0);
        assert_eq!(topic_progress_percent(1, 4), 25);
        assert_eq!(topic_progress_percent(2, 4), 50);
        assert_eq!(topic_progress_percent(3, 4), 75);
        assert_eq!(topic_progress_percent(4, 4), 100);
        assert_eq!(topic_progress_percent(1, 3), 33);
        assert_eq!(topic_progress_percent(2, 3), 67);
        assert_eq!(topic_progress_percent(5, 4), 100);
    }

    #[test]
    fn topic_stats_counts_leaf_tasks_with_subtasks() {
        let tasks = vec![
            TodoTask {
                id: "p1".into(),
                topic_id: "t1".into(),
                parent_task_id: None,
                title: "Parent with subtasks".into(),
                completed: false,
                position: 0,
            },
            TodoTask {
                id: "s1".into(),
                topic_id: "t1".into(),
                parent_task_id: Some("p1".into()),
                title: "Sub 1".into(),
                completed: true,
                position: 0,
            },
            TodoTask {
                id: "s2".into(),
                topic_id: "t1".into(),
                parent_task_id: Some("p1".into()),
                title: "Sub 2".into(),
                completed: false,
                position: 1,
            },
            TodoTask {
                id: "solo".into(),
                topic_id: "t1".into(),
                parent_task_id: None,
                title: "Standalone task".into(),
                completed: true,
                position: 1,
            },
            TodoTask {
                id: "t2-only".into(),
                topic_id: "t2".into(),
                parent_task_id: None,
                title: "Only completed".into(),
                completed: true,
                position: 0,
            },
        ];

        // Leaf tasks in t1: s1 (done), s2 (pending), solo (done) => 2/3 = 67%
        assert_eq!(compute_topic_stats(&tasks, "t1"), (2, 3, 67));
        assert_eq!(compute_topic_stats(&tasks, "t2"), (1, 1, 100));
        assert_eq!(compute_topic_stats(&tasks, "t3"), (0, 0, 0));
    }
}
