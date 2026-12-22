use super::*;
impl Workspace {
    // The rail owns both the uncommitted keyboard highlight and the callback
    // that writes the requested page. Keep them together on a same-page refresh.
    pub fn install(root: &mut dyn Widget, mut row: Row) -> Option<()> {
        let previous = child::<Workspace>(root)?;
        let next = child::<Workspace>(&mut row)?;
        next.requested = previous.requested.clone();
        let missing = next
            .coins
            .rows
            .iter()
            .filter(|o| coins::missing(&o.coin))
            .count();
        let rail = child::<ofw_ui::SideRail>(root)?;
        crate::window::update_badge(rail, missing);
        std::mem::swap(rail, child::<ofw_ui::SideRail>(&mut row)?);
        *child::<Row>(root)? = row;
        Some(())
    }
}
