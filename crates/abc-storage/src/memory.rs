//! In-memory repositories (TASK 003): the second adapter of the ports in
//! `abc-application`, for tests and development without a database file.

use abc_application::{
    AuthorEntry, LibraryStore, PortError, PortResult, SearchFilters, SearchIndex, WorkBundle,
};
use abc_domain::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;

#[derive(Default)]
struct Inner {
    works: BTreeMap<WorkId, Work>,
    authors: HashMap<AuthorId, Author>,
    author_links: Vec<(WorkId, AuthorId, i64, String)>,
    identifiers: Vec<Identifier>,
    manifestations: BTreeMap<ManifestationId, Manifestation>,
    assets: BTreeMap<AssetId, DigitalAsset>,
    objects: HashMap<Cid, StorageObject>,
    blocks: HashMap<Cid, Vec<ContentBlock>>,
    classes: HashMap<Cid, HashSet<StorageClass>>,
    items: HashMap<WorkId, LibraryItem>,
    collections: BTreeMap<CollectionId, Collection>,
    collection_items: Vec<(CollectionId, WorkId, i64)>,
    tags: HashMap<TagId, Tag>,
    work_tags: Vec<(WorkId, TagId)>,
    progress: HashMap<AssetId, ReadingProgress>,
    annotations: BTreeMap<AnnotationId, Annotation>,
    merges: BTreeMap<WorkMergeId, WorkMerge>,
    merge_moves: HashMap<WorkMergeId, (Vec<ManifestationId>, Vec<IdentifierId>)>,
}

impl Inner {
    fn bundle(&self, work: &Work) -> WorkBundle {
        let mut links: Vec<AuthorEntry> = self
            .author_links
            .iter()
            .filter(|(work_id, _, _, _)| *work_id == work.id)
            .filter_map(|(_, author_id, order, role)| {
                self.authors.get(author_id).map(|author| AuthorEntry {
                    author: author.clone(),
                    order: *order,
                    role: role.clone(),
                })
            })
            .collect();
        links.sort_by_key(|entry| entry.order);
        WorkBundle {
            work: work.clone(),
            authors: links,
            identifiers: self.identifiers_for_work(work.id).unwrap_or_default(),
        }
    }

    fn identifiers_for_work(&self, work_id: WorkId) -> PortResult<Vec<Identifier>> {
        Ok(self
            .identifiers
            .iter()
            .filter(|i| i.owner.work_id() == Some(work_id))
            .cloned()
            .collect())
    }

    fn item_mut(&mut self, work_id: &WorkId) -> PortResult<&mut LibraryItem> {
        self.items
            .get_mut(work_id)
            .ok_or_else(|| PortError::not_found(format!("library item for work {work_id}")))
    }

    fn check_work(&self, source: &WorkId, target: &WorkId) -> PortResult<()> {
        if !self.works.contains_key(source) {
            return Err(PortError::not_found(format!("source work {source}")));
        }
        if !self.works.contains_key(target) {
            return Err(PortError::not_found(format!("target work {target}")));
        }
        Ok(())
    }
}

/// In-memory library store + search index.
#[derive(Default)]
pub struct InMemoryLibrary {
    inner: Mutex<Inner>,
}

impl InMemoryLibrary {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> PortResult<std::sync::MutexGuard<'_, Inner>> {
        self.inner
            .lock()
            .map_err(|_| PortError::storage("in-memory store lock poisoned"))
    }
}

impl LibraryStore for InMemoryLibrary {
    fn create_work(
        &self,
        work: &Work,
        authors: &[AuthorEntry],
        identifiers: &[Identifier],
    ) -> PortResult<()> {
        work.validate()?;
        for entry in authors {
            entry.author.validate()?;
        }
        let mut inner = self.lock()?;
        if inner.works.contains_key(&work.id) {
            return Err(PortError::conflict(format!(
                "work {} already exists",
                work.id
            )));
        }
        for entry in authors {
            inner
                .authors
                .entry(entry.author.id)
                .or_insert_with(|| entry.author.clone());
            inner
                .author_links
                .push((work.id, entry.author.id, entry.order, entry.role.clone()));
        }
        inner.identifiers.extend(identifiers.iter().cloned());
        inner
            .items
            .insert(work.id, LibraryItem::new(work.id, work.created_at));
        inner.works.insert(work.id, work.clone());
        Ok(())
    }

    fn get_work(&self, id: &WorkId) -> PortResult<Option<WorkBundle>> {
        let inner = self.lock()?;
        Ok(inner.works.get(id).map(|w| inner.bundle(w)))
    }

    fn list_works(&self) -> PortResult<Vec<WorkBundle>> {
        let inner = self.lock()?;
        let mut works: Vec<&Work> = inner.works.values().collect();
        works.sort_by_key(|w| (w.created_at, w.id));
        Ok(works.iter().map(|w| inner.bundle(w)).collect())
    }

    fn update_work(&self, work: &Work) -> PortResult<()> {
        work.validate()?;
        let mut inner = self.lock()?;
        if !inner.works.contains_key(&work.id) {
            return Err(PortError::not_found(format!("work {}", work.id)));
        }
        inner.works.insert(work.id, work.clone());
        Ok(())
    }

    fn replace_work_authors(&self, work_id: &WorkId, authors: &[AuthorEntry]) -> PortResult<()> {
        for entry in authors {
            entry.author.validate()?;
        }
        let mut inner = self.lock()?;
        if !inner.works.contains_key(work_id) {
            return Err(PortError::not_found(format!("work {work_id}")));
        }
        inner.author_links.retain(|(id, _, _, _)| id != work_id);
        for entry in authors {
            inner
                .authors
                .entry(entry.author.id)
                .or_insert_with(|| entry.author.clone());
            inner
                .author_links
                .push((*work_id, entry.author.id, entry.order, entry.role.clone()));
        }
        Ok(())
    }

    fn create_manifestation(&self, manifestation: &Manifestation) -> PortResult<()> {
        self.create_manifestation_with_identifiers(manifestation, &[])
    }

    fn create_manifestation_with_identifiers(
        &self,
        manifestation: &Manifestation,
        identifiers: &[Identifier],
    ) -> PortResult<()> {
        manifestation.validate()?;
        let mut inner = self.lock()?;
        if !inner.works.contains_key(&manifestation.work_id) {
            return Err(PortError::not_found(format!(
                "work {}",
                manifestation.work_id
            )));
        }
        inner
            .manifestations
            .insert(manifestation.id, manifestation.clone());
        inner.identifiers.extend(identifiers.iter().cloned());
        Ok(())
    }

    fn get_manifestation(&self, id: &ManifestationId) -> PortResult<Option<Manifestation>> {
        Ok(self.lock()?.manifestations.get(id).cloned())
    }

    fn list_manifestations(&self, work_id: &WorkId) -> PortResult<Vec<Manifestation>> {
        let inner = self.lock()?;
        let mut list: Vec<Manifestation> = inner
            .manifestations
            .values()
            .filter(|m| m.work_id == *work_id)
            .cloned()
            .collect();
        list.sort_by_key(|m| (m.created_at, m.id));
        Ok(list)
    }

    fn add_identifier(&self, identifier: &Identifier) -> PortResult<()> {
        let mut inner = self.lock()?;
        let dup = inner.identifiers.iter().any(|i| i.id == identifier.id);
        if dup {
            return Err(PortError::conflict(format!(
                "identifier {} already exists",
                identifier.id
            )));
        }
        inner.identifiers.push(identifier.clone());
        Ok(())
    }

    fn identifiers_for_work(&self, work_id: &WorkId) -> PortResult<Vec<Identifier>> {
        self.lock()?.identifiers_for_work(*work_id)
    }

    fn identifiers_for_manifestation(
        &self,
        manifestation_id: &ManifestationId,
    ) -> PortResult<Vec<Identifier>> {
        let inner = self.lock()?;
        Ok(inner
            .identifiers
            .iter()
            .filter(|i| i.owner.manifestation_id() == Some(*manifestation_id))
            .cloned()
            .collect())
    }

    fn find_identifiers(
        &self,
        identifier_type: IdentifierType,
        value: &str,
    ) -> PortResult<Vec<Identifier>> {
        let inner = self.lock()?;
        Ok(inner
            .identifiers
            .iter()
            .filter(|i| i.identifier_type == identifier_type && i.value == value)
            .cloned()
            .collect())
    }

    fn create_asset(
        &self,
        asset: &DigitalAsset,
        object: &StorageObject,
        classes: &[StorageClass],
    ) -> PortResult<()> {
        asset.validate()?;
        object.validate()?;
        let mut inner = self.lock()?;
        if !inner.manifestations.contains_key(&asset.manifestation_id) {
            return Err(PortError::not_found(format!(
                "manifestation {}",
                asset.manifestation_id
            )));
        }
        if inner.assets.contains_key(&asset.id) {
            return Err(PortError::conflict(format!(
                "asset {} already exists",
                asset.id
            )));
        }
        inner
            .objects
            .entry(object.cid.clone())
            .or_insert_with(|| object.clone());
        inner.assets.insert(asset.id, asset.clone());
        let set = inner.classes.entry(asset.cid.clone()).or_default();
        set.extend(classes.iter().copied());
        Ok(())
    }

    fn get_asset(&self, id: &AssetId) -> PortResult<Option<DigitalAsset>> {
        Ok(self.lock()?.assets.get(id).cloned())
    }

    fn set_distribution_consent(&self, asset_id: &AssetId, consent: bool) -> PortResult<()> {
        let mut inner = self.lock()?;
        let asset = inner
            .assets
            .get_mut(asset_id)
            .ok_or_else(|| PortError::not_found(format!("asset {asset_id}")))?;
        asset.distribution_consent = consent;
        Ok(())
    }

    fn find_asset_by_cid(&self, cid: &Cid) -> PortResult<Option<DigitalAsset>> {
        let inner = self.lock()?;
        Ok(inner.assets.values().find(|a| &a.cid == cid).cloned())
    }

    fn list_assets_for_manifestation(
        &self,
        manifestation_id: &ManifestationId,
    ) -> PortResult<Vec<DigitalAsset>> {
        let inner = self.lock()?;
        let mut list: Vec<DigitalAsset> = inner
            .assets
            .values()
            .filter(|a| a.manifestation_id == *manifestation_id)
            .cloned()
            .collect();
        list.sort_by_key(|a| (a.created_at, a.id));
        Ok(list)
    }

    fn get_storage_object(&self, cid: &Cid) -> PortResult<Option<StorageObject>> {
        Ok(self.lock()?.objects.get(cid).cloned())
    }

    fn list_storage_objects(&self) -> PortResult<Vec<StorageObject>> {
        let inner = self.lock()?;
        let mut objects: Vec<StorageObject> = inner.objects.values().cloned().collect();
        objects.sort_by(|a, b| a.cid.cmp(&b.cid));
        Ok(objects)
    }

    fn save_content_blocks(&self, cid: &Cid, blocks: &[ContentBlock]) -> PortResult<()> {
        for block in blocks {
            block.validate()?;
            if &block.asset_cid != cid {
                return Err(PortError::invalid(format!(
                    "block belongs to {} not {cid}",
                    block.asset_cid
                )));
            }
        }
        self.lock()?.blocks.insert(cid.clone(), blocks.to_vec());
        Ok(())
    }

    fn content_blocks(&self, cid: &Cid) -> PortResult<Vec<ContentBlock>> {
        Ok(self.lock()?.blocks.get(cid).cloned().unwrap_or_default())
    }

    fn set_verification(&self, cid: &Cid, status: VerificationStatus, at: i64) -> PortResult<()> {
        let mut inner = self.lock()?;
        let object = inner
            .objects
            .get_mut(cid)
            .ok_or_else(|| PortError::not_found(format!("storage object {cid}")))?;
        object.verification_status = status;
        object.last_verified_at = Some(at);
        Ok(())
    }

    fn add_storage_class(&self, cid: &Cid, class: StorageClass, _at: i64) -> PortResult<()> {
        let mut inner = self.lock()?;
        if !inner.objects.contains_key(cid) {
            return Err(PortError::not_found(format!("storage object {cid}")));
        }
        inner.classes.entry(cid.clone()).or_default().insert(class);
        Ok(())
    }

    fn storage_classes(&self, cid: &Cid) -> PortResult<Vec<StorageClass>> {
        let inner = self.lock()?;
        let mut classes: Vec<StorageClass> = inner
            .classes
            .get(cid)
            .map(|set| set.iter().copied().collect())
            .unwrap_or_default();
        classes.sort_by_key(|c| format!("{c:?}"));
        Ok(classes)
    }

    fn delete_manifestation(&self, manifestation_id: &ManifestationId) -> PortResult<()> {
        let mut inner = self.lock()?;
        if inner.manifestations.remove(manifestation_id).is_none() {
            return Err(PortError::not_found(format!(
                "manifestation {manifestation_id}"
            )));
        }
        inner.identifiers.retain(|identifier| {
            !matches!(identifier.owner, IdentifierOwner::Manifestation(id) if id == *manifestation_id)
        });
        Ok(())
    }

    fn delete_work(&self, work_id: &WorkId) -> PortResult<()> {
        let mut inner = self.lock()?;
        if inner.works.remove(work_id).is_none() {
            return Err(PortError::not_found(format!("work {work_id}")));
        }
        let manifestation_ids: Vec<ManifestationId> = inner
            .manifestations
            .values()
            .filter(|m| m.work_id == *work_id)
            .map(|m| m.id)
            .collect();
        inner.manifestations.retain(|_, m| m.work_id != *work_id);
        inner.identifiers.retain(|identifier| {
            !matches!(identifier.owner, IdentifierOwner::Work(id) if id == *work_id)
                && !matches!(identifier.owner, IdentifierOwner::Manifestation(id) if manifestation_ids.contains(&id))
        });
        inner.items.remove(work_id);
        inner.author_links.retain(|(wid, _, _, _)| wid != work_id);
        inner.work_tags.retain(|(wid, _)| wid != work_id);
        inner
            .assets
            .retain(|_, asset| !manifestation_ids.contains(&asset.manifestation_id));
        Ok(())
    }

    fn delete_asset(&self, asset_id: &AssetId) -> PortResult<()> {
        let mut inner = self.lock()?;
        if inner.assets.remove(asset_id).is_none() {
            return Err(PortError::not_found(format!("asset {asset_id}")));
        }
        inner.progress.remove(asset_id);
        inner
            .annotations
            .retain(|_, annotation| annotation.asset_id != *asset_id);
        Ok(())
    }

    fn delete_storage_object(&self, cid: &Cid) -> PortResult<()> {
        let mut inner = self.lock()?;
        if inner.objects.remove(cid).is_none() {
            return Err(PortError::not_found(format!("storage object {cid}")));
        }
        inner.classes.remove(cid);
        inner.blocks.remove(cid);
        Ok(())
    }

    fn get_library_item(&self, work_id: &WorkId) -> PortResult<Option<LibraryItem>> {
        Ok(self.lock()?.items.get(work_id).cloned())
    }

    fn set_reading_status(&self, work_id: &WorkId, status: ReadingStatus) -> PortResult<()> {
        self.lock()?.item_mut(work_id)?.reading_status = status;
        Ok(())
    }

    fn set_favorite(&self, work_id: &WorkId, favorite: bool) -> PortResult<()> {
        self.lock()?.item_mut(work_id)?.is_favorite = favorite;
        Ok(())
    }

    fn set_pinned(&self, work_id: &WorkId, pinned: bool) -> PortResult<()> {
        self.lock()?.item_mut(work_id)?.is_pinned = pinned;
        Ok(())
    }

    fn touch_opened(&self, work_id: &WorkId, at: i64) -> PortResult<()> {
        self.lock()?.item_mut(work_id)?.last_opened_at = Some(at);
        Ok(())
    }

    fn save_progress(&self, progress: &ReadingProgress) -> PortResult<()> {
        progress.validate()?;
        self.lock()?
            .progress
            .insert(progress.asset_id, progress.clone());
        Ok(())
    }

    fn get_progress(&self, asset_id: &AssetId) -> PortResult<Option<ReadingProgress>> {
        Ok(self.lock()?.progress.get(asset_id).cloned())
    }

    fn add_annotation(&self, annotation: &Annotation) -> PortResult<()> {
        annotation.validate()?;
        self.lock()?
            .annotations
            .insert(annotation.id, annotation.clone());
        Ok(())
    }

    fn list_annotations(&self, asset_id: &AssetId) -> PortResult<Vec<Annotation>> {
        let inner = self.lock()?;
        let mut list: Vec<Annotation> = inner
            .annotations
            .values()
            .filter(|a| a.asset_id == *asset_id)
            .cloned()
            .collect();
        list.sort_by_key(|a| (a.created_at, a.id));
        Ok(list)
    }

    fn delete_annotation(&self, id: &AnnotationId) -> PortResult<()> {
        if self.lock()?.annotations.remove(id).is_none() {
            return Err(PortError::not_found(format!("annotation {id}")));
        }
        Ok(())
    }

    fn create_collection(&self, collection: &Collection) -> PortResult<()> {
        collection.validate()?;
        self.lock()?
            .collections
            .insert(collection.id, collection.clone());
        Ok(())
    }

    fn list_collections(&self) -> PortResult<Vec<Collection>> {
        Ok(self.lock()?.collections.values().cloned().collect())
    }

    fn add_collection_item(
        &self,
        collection_id: &CollectionId,
        work_id: &WorkId,
        position: i64,
    ) -> PortResult<()> {
        let mut inner = self.lock()?;
        if let Some(entry) = inner
            .collection_items
            .iter_mut()
            .find(|(c, w, _)| *c == *collection_id && *w == *work_id)
        {
            entry.2 = position;
        } else {
            inner
                .collection_items
                .push((*collection_id, *work_id, position));
        }
        Ok(())
    }

    fn collection_works(&self, collection_id: &CollectionId) -> PortResult<Vec<WorkId>> {
        let inner = self.lock()?;
        let mut items: Vec<(i64, WorkId)> = inner
            .collection_items
            .iter()
            .filter(|(c, _, _)| *c == *collection_id)
            .map(|(_, w, pos)| (*pos, *w))
            .collect();
        items.sort();
        Ok(items.into_iter().map(|(_, w)| w).collect())
    }

    fn get_or_create_tag(&self, name: &str) -> PortResult<Tag> {
        let trimmed = name.trim();
        Tag {
            id: TagId::new_v7(),
            name: trimmed.to_string(),
        }
        .validate()?;
        let mut inner = self.lock()?;
        if let Some(tag) = inner
            .tags
            .values()
            .find(|t| t.name.eq_ignore_ascii_case(trimmed))
        {
            return Ok(tag.clone());
        }
        let tag = Tag {
            id: TagId::new_v7(),
            name: trimmed.to_string(),
        };
        inner.tags.insert(tag.id, tag.clone());
        Ok(tag)
    }

    fn tag_work(&self, work_id: &WorkId, tag_id: &TagId) -> PortResult<()> {
        let mut inner = self.lock()?;
        let pair = (*work_id, *tag_id);
        if !inner.work_tags.contains(&pair) {
            inner.work_tags.push(pair);
        }
        Ok(())
    }

    fn untag_work(&self, work_id: &WorkId, tag_id: &TagId) -> PortResult<()> {
        self.lock()?
            .work_tags
            .retain(|(w, t)| !(*w == *work_id && *t == *tag_id));
        Ok(())
    }

    fn tags_for_work(&self, work_id: &WorkId) -> PortResult<Vec<Tag>> {
        let inner = self.lock()?;
        let mut tags: Vec<Tag> = inner
            .work_tags
            .iter()
            .filter(|(w, _)| *w == *work_id)
            .filter_map(|(_, t)| inner.tags.get(t).cloned())
            .collect();
        tags.sort_by_key(|t| t.name.to_lowercase());
        Ok(tags)
    }

    fn merge_works(
        &self,
        source: &WorkId,
        target: &WorkId,
        reason: &str,
        now: i64,
    ) -> PortResult<WorkMerge> {
        let merge = WorkMerge {
            id: WorkMergeId::new_v7(),
            source_work_id: *source,
            target_work_id: *target,
            reason: reason.to_string(),
            merged_at: now,
            reverted_at: None,
        };
        merge.validate()?;
        let mut inner = self.lock()?;
        inner.check_work(source, target)?;
        let active = inner
            .merges
            .values()
            .any(|m| m.source_work_id == *source && m.reverted_at.is_none());
        if active {
            return Err(PortError::conflict(format!(
                "work {source} already has an active merge"
            )));
        }
        let moved_manifestations: Vec<ManifestationId> = inner
            .manifestations
            .values()
            .filter(|m| m.work_id == *source)
            .map(|m| m.id)
            .collect();
        let moved_identifiers: Vec<IdentifierId> = inner
            .identifiers
            .iter()
            .filter(|i| i.owner.work_id() == Some(*source))
            .map(|i| i.id)
            .collect();
        for m in inner.manifestations.values_mut() {
            if m.work_id == *source {
                m.work_id = *target;
            }
        }
        for identifier in inner.identifiers.iter_mut() {
            if identifier.owner.work_id() == Some(*source) {
                identifier.owner = IdentifierOwner::Work(*target);
            }
        }
        inner
            .merge_moves
            .insert(merge.id, (moved_manifestations, moved_identifiers));
        inner.merges.insert(merge.id, merge.clone());
        Ok(merge)
    }

    fn unmerge_works(&self, merge_id: &WorkMergeId, now: i64) -> PortResult<WorkMerge> {
        let mut inner = self.lock()?;
        let merge = inner
            .merges
            .get(merge_id)
            .cloned()
            .ok_or_else(|| PortError::not_found(format!("work merge {merge_id}")))?;
        if merge.reverted_at.is_some() {
            return Err(PortError::conflict(format!(
                "work merge {merge_id} was already reverted"
            )));
        }
        if let Some((manifestations, identifiers)) = inner.merge_moves.get(merge_id).cloned() {
            for id in &manifestations {
                if let Some(m) = inner.manifestations.get_mut(id) {
                    if m.work_id == merge.target_work_id {
                        m.work_id = merge.source_work_id;
                    }
                }
            }
            for id in &identifiers {
                for identifier in inner.identifiers.iter_mut() {
                    if identifier.id == *id
                        && identifier.owner.work_id() == Some(merge.target_work_id)
                    {
                        identifier.owner = IdentifierOwner::Work(merge.source_work_id);
                    }
                }
            }
        }
        let reverted = WorkMerge {
            reverted_at: Some(now),
            ..merge
        };
        inner.merges.insert(*merge_id, reverted.clone());
        Ok(reverted)
    }

    fn get_work_merge(&self, id: &WorkMergeId) -> PortResult<Option<WorkMerge>> {
        Ok(self.lock()?.merges.get(id).cloned())
    }
}

impl SearchIndex for InMemoryLibrary {
    fn search(&self, query: &str, filters: SearchFilters) -> PortResult<Vec<WorkBundle>> {
        let tokens: Vec<String> = query
            .split_whitespace()
            .map(|t| {
                t.chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect::<String>()
                    .to_lowercase()
            })
            .filter(|t| !t.is_empty())
            .collect();
        let all = self.list_works()?;
        Ok(all
            .into_iter()
            .filter(|bundle| {
                let lang_ok = filters.language.as_ref().is_none_or(|lang| {
                    bundle
                        .work
                        .language
                        .as_deref()
                        .is_some_and(|l| l.eq_ignore_ascii_case(lang))
                });
                let from_ok = filters
                    .year_from
                    .is_none_or(|from| bundle.work.publication_year.is_some_and(|y| y >= from));
                let to_ok = filters
                    .year_to
                    .is_none_or(|to| bundle.work.publication_year.is_some_and(|y| y <= to));
                let type_ok = filters
                    .work_type
                    .is_none_or(|kind| bundle.work.work_type == kind);
                if !(lang_ok && from_ok && to_ok && type_ok) {
                    return false;
                }
                if tokens.is_empty() {
                    return true;
                }
                let mut haystack = format!(
                    "{} {} {} ",
                    bundle.work.title,
                    bundle.work.subtitle.clone().unwrap_or_default(),
                    bundle.work.abstract_text.clone().unwrap_or_default()
                )
                .to_lowercase();
                for entry in &bundle.authors {
                    haystack.push_str(&entry.author.display_name.to_lowercase());
                    haystack.push(' ');
                }
                tokens.iter().all(|t| haystack.contains(t.as_str()))
            })
            .collect())
    }

    fn rebuild(&self) -> PortResult<()> {
        // In-memory search scans live data; there is no derived index.
        Ok(())
    }
}
