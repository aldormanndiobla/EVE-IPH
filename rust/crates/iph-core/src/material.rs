//! `Material` and the running-total list the calculations are built on.

/// An item and quantity, priced per unit.
#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    pub type_id: i64,
    pub name: String,
    pub group: String,
    pub quantity: i64,
    /// Volume of one unit.
    pub volume: f64,
    pub price: f64,
    /// ME of the blueprint that builds this item, if there is one.
    pub me: Option<i64>,
    pub build: bool,
    total_cost: f64,
}

impl Material {
    pub fn new(type_id: i64, name: impl Into<String>, group: impl Into<String>, quantity: i64, volume: f64, price: f64) -> Self {
        Self {
            type_id,
            name: name.into(),
            group: group.into(),
            quantity,
            volume,
            price,
            me: None,
            build: false,
            total_cost: price * quantity as f64,
        }
    }

    pub fn total_cost(&self) -> f64 {
        self.total_cost
    }

    pub fn total_volume(&self) -> f64 {
        self.volume * self.quantity as f64
    }

    /// Changes the quantity and recalculates the total from the unit price.
    pub fn set_quantity(&mut self, quantity: i64) {
        self.quantity = quantity;
        self.total_cost = self.price * quantity as f64;
    }

    pub fn set_price(&mut self, price: f64) {
        self.price = price;
        self.total_cost = price * self.quantity as f64;
    }

    /// Adds quantity and cost, leaving `price` as the new average.
    fn adjust(&mut self, quantity: i64, cost: f64) {
        self.quantity += quantity;
        self.total_cost += cost;
        if self.quantity != 0 {
            self.price = self.total_cost / self.quantity as f64;
        }
    }

    fn same_entry(&self, other: &Material) -> bool {
        self.name == other.name && self.group == other.group && self.me == other.me
    }
}

/// Materials merged by name, group and ME, with running cost and volume.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Materials {
    list: Vec<Material>,
    total_cost: f64,
    total_volume: f64,
}

impl Materials {
    pub fn iter(&self) -> std::slice::Iter<'_, Material> {
        self.list.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn total_cost(&self) -> f64 {
        self.total_cost
    }

    pub fn total_volume(&self) -> f64 {
        self.total_volume
    }

    /// Adds a material, merging it with a matching entry at the average price.
    pub fn insert(&mut self, mut material: Material) {
        self.total_cost += material.total_cost;
        self.total_volume += material.total_volume();
        if let Some(i) = self.list.iter().position(|m| m.same_entry(&material)) {
            let existing = self.list.remove(i);
            material.adjust(existing.quantity, existing.total_cost);
        }
        self.list.push(material);
    }

    pub fn extend(&mut self, other: &Materials) {
        for m in &other.list {
            self.insert(m.clone());
        }
    }

    /// Takes the material's quantity off its entry, dropping it if used up.
    pub fn remove(&mut self, material: &Material) {
        if let Some(i) = self.list.iter().position(|m| m.same_entry(material)) {
            let mut existing = self.list.remove(i);
            if existing.quantity != material.quantity {
                existing.adjust(-material.quantity, -material.total_cost);
                self.list.push(existing);
            }
        }
        self.total_cost -= material.total_cost;
        self.total_volume -= material.total_volume();
    }

    pub fn find_name(&self, name: &str) -> Option<&Material> {
        self.list.iter().find(|m| m.name == name)
    }

    pub fn find_type(&self, type_id: i64) -> Option<&Material> {
        self.list.iter().find(|m| m.type_id == type_id)
    }

    pub fn sorted_by_cost(&self) -> Vec<&Material> {
        let mut v: Vec<_> = self.list.iter().collect();
        v.sort_by(|a, b| b.total_cost.total_cmp(&a.total_cost).then_with(|| a.name.cmp(&b.name)));
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trit(quantity: i64) -> Material {
        Material::new(34, "Tritanium", "Mineral", quantity, 0.01, 5.0)
    }

    #[test]
    fn merges_and_tracks_totals() {
        let mut list = Materials::default();
        list.insert(trit(100));
        list.insert(trit(50));
        assert_eq!(list.len(), 1);
        assert_eq!(list.find_type(34).unwrap().quantity, 150);
        assert_eq!(list.total_cost(), 750.0);
        list.remove(&trit(30));
        assert_eq!(list.find_type(34).unwrap().quantity, 120);
        assert_eq!(list.total_cost(), 600.0);
        list.remove(&trit(120));
        assert!(list.is_empty());
        assert_eq!(list.total_cost(), 0.0);
    }

    #[test]
    fn different_me_stays_separate() {
        let mut list = Materials::default();
        let mut other = trit(1);
        other.me = Some(10);
        list.insert(trit(1));
        list.insert(other);
        assert_eq!(list.len(), 2);
    }

    #[test]
    fn merging_averages_the_price() {
        let mut list = Materials::default();
        let mut dear = trit(100);
        dear.set_price(7.0);
        list.insert(trit(100));
        list.insert(dear);
        assert_eq!(list.find_type(34).unwrap().price, 6.0);
        assert_eq!(list.total_cost(), 1200.0);
    }
}
