<script setup lang="ts">
import DetailCard from './DetailCard.vue';
import UiIcon from './UiIcon.vue';

defineProps<{ note: string; editable?: boolean }>();
defineEmits<{ edit: [] }>();
</script>

<template>
  <DetailCard v-if="note" class="record-note-card" title="备注" icon="note">
    <template v-if="editable" #actions>
      <button type="button" class="record-detail-action" @click="$emit('edit')"
        ><UiIcon name="edit" />编辑备注</button
      >
    </template>
    <p>{{ note }}</p>
  </DetailCard>
</template>

<style scoped>
p {
  margin: 0;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  user-select: text;
}
</style>
