use serde_json::{json, Value};

/// An issued capability for the main one-outfit try-on path.
/// Its fields stay private so UI code cannot mark an arbitrary product as runnable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TryOnPlan {
    avatar_product_key: String,
    item_product_key: String,
    item_product_id: String,
    route: String,
}

impl TryOnPlan {
    pub fn issue(
        avatar_product_key: &str,
        item_product_key: &str,
        item_product_id: &str,
        selection_role: &str,
        route: &str,
        executable_prefab: bool,
    ) -> Option<Self> {
        let (avatar_product_key, item_product_key, item_product_id) = (
            avatar_product_key.trim(),
            item_product_key.trim(),
            item_product_id.trim(),
        );
        if avatar_product_key.is_empty()
            || item_product_key.is_empty()
            || item_product_id.is_empty()
            || selection_role != "clothing"
            || !executable_prefab
            || !matches!(
                route,
                "ready_free" | "ready_paid" | "adapt_free" | "adapt_paid" | "manual"
            )
        {
            return None;
        }
        Some(Self {
            avatar_product_key: avatar_product_key.to_owned(),
            item_product_key: item_product_key.to_owned(),
            item_product_id: item_product_id.to_owned(),
            route: route.to_owned(),
        })
    }

    pub fn avatar_product_key(&self) -> &str {
        &self.avatar_product_key
    }
    pub fn item_product_key(&self) -> &str {
        &self.item_product_key
    }

    pub fn to_value(&self) -> Value {
        json!({
            "avatar_product_key": self.avatar_product_key,
            "item_product_key": self.item_product_key,
            "item_product_id": self.item_product_id,
            "route": self.route,
        })
    }

    /// Verify the persisted capability against the accepted request before Unity work starts.
    pub fn validate_handoff(value: &Value, request: &Value) -> Result<Self, String> {
        let plan = Self::issue(
            value["avatar_product_key"].as_str().unwrap_or(""),
            value["item_product_key"].as_str().unwrap_or(""),
            value["item_product_id"].as_str().unwrap_or(""),
            "clothing",
            value["route"].as_str().unwrap_or(""),
            true,
        )
        .ok_or_else(|| "試着計画が不正または未対応です。衣装を選び直してください。".to_owned())?;
        let items = request["items"].as_array();
        let avatar_prefab_ready = request["avatar_prefab_guid"]
            .as_str()
            .is_some_and(|guid| !guid.trim().is_empty());
        if request["avatar_product_key"].as_str() != Some(plan.avatar_product_key())
            || items.map_or(true, |items| {
                items.len() != 1
                    || items[0]["product_key"].as_str() != Some(plan.item_product_key())
                    || items[0]["product_id"].as_str() != Some(plan.item_product_id.as_str())
                    || items[0]["prefab_guid"]
                        .as_str()
                        .map_or(true, |guid| guid.trim().is_empty())
            })
            || !avatar_prefab_ready
            || request["compatibility_confirmed"].as_bool() != Some(true)
            || !matches!(
                request["compatibility_source"].as_str(),
                Some("manual" | "previous_upload" | "mochifitter")
            )
        {
            return Err(
                "試着計画と保存済みの衣装選択が一致しません。再同期して選び直してください。"
                    .to_owned(),
            );
        }
        Ok(plan)
    }

    pub fn validate_request_handoff(request: &Value) -> Result<Option<Self>, String> {
        match request.get("tryon_plan") {
            Some(value) => Self::validate_handoff(value, request).map(Some),
            None if request["origin"].as_str() == Some("main_tryon") => {
                Err("有効な試着計画がありません。衣装を選び直してください。".to_owned())
            }
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item577_d4vve_supported_clothing_issues_plan() {
        let plan = TryOnPlan::issue(
            "avatar:D4VVE",
            "item:dress",
            "D4VVE-outfit",
            "clothing",
            "ready_free",
            true,
        )
        .unwrap();
        assert_eq!(plan.avatar_product_key(), "avatar:D4VVE");
        assert_eq!(plan.item_product_key(), "item:dress");
    }

    #[test]
    fn item577_bcp15_parasol_is_not_a_tryon_clothing_plan() {
        assert!(TryOnPlan::issue(
            "avatar:D4VVE",
            "item:BCP-15",
            "BCP-15",
            "accessory",
            "ready_free",
            false
        )
        .is_none());
    }

    #[test]
    fn item577_non_clothing_role_is_rejected_even_with_executable_prefab() {
        assert!(TryOnPlan::issue(
            "avatar:D4VVE",
            "item:accessory",
            "accessory-id",
            "accessory",
            "ready_free",
            true
        )
        .is_none());
    }

    #[test]
    fn item577_guard_removal_regression_fails_for_unavailable_prefab() {
        // If the executable-prefab gate is removed from issue(), this assertion fails.
        assert!(TryOnPlan::issue(
            "avatar:D4VVE",
            "item:missing",
            "missing",
            "clothing",
            "ready_free",
            false
        )
        .is_none());
    }

    #[test]
    fn handoff_requires_same_plan_and_confirmed_request() {
        let plan = TryOnPlan::issue("av", "dress", "id", "clothing", "ready_free", true).unwrap();
        let mut request = json!({"origin":"main_tryon", "avatar_product_key":"av", "avatar_prefab_guid":"a", "items":[{"product_key":"dress", "product_id":"id", "prefab_guid":"d"}], "compatibility_confirmed":true, "compatibility_source":"manual"});
        assert!(TryOnPlan::validate_handoff(&plan.to_value(), &request).is_ok());
        request["items"][0]["product_key"] = json!("paras ol");
        assert!(TryOnPlan::validate_handoff(&plan.to_value(), &request).is_err());
    }

    #[test]
    fn main_tryon_handoff_without_plan_is_rejected() {
        let request = json!({"origin":"main_tryon", "avatar_product_key":"av", "avatar_prefab_guid":"a", "items":[{"product_key":"dress", "product_id":"id", "prefab_guid":"d"}], "compatibility_confirmed":true, "compatibility_source":"manual"});
        assert!(TryOnPlan::validate_request_handoff(&request).is_err());
    }
}
