//! A generational arena addressed by packed `u32` handles, which cross the
//! wasm boundary as plain JavaScript numbers.
//!
//! Layout: the low 20 bits are the slot index, the high 12 bits the slot
//! generation. Generations start at 1, so `0` is never a valid handle.

const INDEX_BITS: u32 = 20;
const INDEX_MASK: u32 = (1 << INDEX_BITS) - 1;
const MAX_GENERATION: u32 = u32::MAX >> INDEX_BITS;

struct Slot<T> {
    generation: u32,
    value: Option<T>,
}

pub struct Arena<T> {
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
}

impl<T> Default for Arena<T> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
        }
    }
}

fn pack(index: u32, generation: u32) -> u32 {
    (generation << INDEX_BITS) | index
}

impl<T> Arena<T> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, value: T) -> u32 {
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            slot.value = Some(value);
            return pack(index, slot.generation);
        }
        let index = self.slots.len() as u32;
        assert!(index <= INDEX_MASK, "arena is full");
        self.slots.push(Slot {
            generation: 1,
            value: Some(value),
        });
        pack(index, 1)
    }

    fn slot_index(&self, handle: u32) -> Option<usize> {
        let index = (handle & INDEX_MASK) as usize;
        let slot = self.slots.get(index)?;
        (slot.generation == handle >> INDEX_BITS && slot.value.is_some()).then_some(index)
    }

    pub fn contains(&self, handle: u32) -> bool {
        self.slot_index(handle).is_some()
    }

    pub fn get(&self, handle: u32) -> Option<&T> {
        let index = self.slot_index(handle)?;
        self.slots[index].value.as_ref()
    }

    pub fn get_mut(&mut self, handle: u32) -> Option<&mut T> {
        let index = self.slot_index(handle)?;
        self.slots[index].value.as_mut()
    }

    pub fn remove(&mut self, handle: u32) -> Option<T> {
        let index = self.slot_index(handle)?;
        let slot = &mut self.slots[index];
        let value = slot.value.take();
        // A slot that has used up its generations is retired, so that a stale
        // handle can never alias a newer value.
        if slot.generation < MAX_GENERATION {
            slot.generation += 1;
            self.free.push(index as u32);
        }
        value
    }

    pub fn len(&self) -> usize {
        self.iter().count()
    }

    pub fn is_empty(&self) -> bool {
        self.iter().next().is_none()
    }

    pub fn iter(&self) -> impl Iterator<Item = (u32, &T)> {
        self.slots.iter().enumerate().filter_map(|(i, slot)| {
            let value = slot.value.as_ref()?;
            Some((pack(i as u32, slot.generation), value))
        })
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (u32, &mut T)> {
        self.slots.iter_mut().enumerate().filter_map(|(i, slot)| {
            let generation = slot.generation;
            let value = slot.value.as_mut()?;
            Some((pack(i as u32, generation), value))
        })
    }

    pub fn handles(&self) -> Vec<u32> {
        self.iter().map(|(handle, _)| handle).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_handles_are_rejected_after_slot_reuse() {
        let mut arena = Arena::new();
        let a = arena.insert("a");
        assert_ne!(a, 0);
        assert_eq!(arena.remove(a), Some("a"));
        let b = arena.insert("b");
        assert_ne!(a, b);
        assert_eq!(arena.get(a), None);
        assert_eq!(arena.get(b), Some(&"b"));
        assert_eq!(arena.remove(a), None);
        assert_eq!(arena.len(), 1);
    }

    #[test]
    fn exhausted_slots_are_retired() {
        let mut arena = Arena::new();
        let first = arena.insert(0u32);
        let mut last = first;
        for i in 0..MAX_GENERATION + 2 {
            arena.remove(last);
            last = arena.insert(i);
            assert_ne!(last, first);
        }
        assert!(!arena.contains(first));
    }
}
