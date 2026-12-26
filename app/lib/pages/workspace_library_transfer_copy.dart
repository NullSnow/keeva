import '../src/rust/api/session_views.dart';
import '../src/rust/api/workspace_transfer.dart';

String targetSlotLabel(TargetSlotView slot) => switch (slot) {
  TargetSlotView.title => '标题',
  TargetSlotView.username => '用户名',
  TargetSlotView.password => '密码',
  TargetSlotView.url => '网址',
  TargetSlotView.totp => '二次验证码',
  TargetSlotView.groupPath => '分组',
  TargetSlotView.notes => '备注',
  TargetSlotView.tags => '标签',
  TargetSlotView.bankCardFields => '银行卡字段',
  TargetSlotView.identityFields => '身份字段',
  TargetSlotView.serverFields => '服务器字段',
  TargetSlotView.passkeyBundle => '通行密钥',
  TargetSlotView.attachmentBundle => '附件',
  TargetSlotView.customPlain => '自定义字段',
  TargetSlotView.customProtected => '受保护字段',
  TargetSlotView.ignore => '不导入',
};

String transferErrorText(TransferErrorView error) => switch (error) {
  TransferErrorView.kdbxFileUseVaultOpen => 'KDBX 文件请直接从「密码库」打开',
  TransferErrorView.encryptedExportUnsupported => '请先在原应用中导出未加密文件',
  TransferErrorView.emptySource => '文件中没有可导入的条目',
  TransferErrorView.unrecognizedFormat => '不支持此文件格式',
  TransferErrorView.tooLarge => '所选文件超过大小限制',
  TransferErrorView.tooManyItems => '文件中的条目数量超出上限',
  TransferErrorView.resourceLimit => '文件中的附件或目录层级超出上限',
  TransferErrorView.corrupted => '文件内容已损坏，无法解析',
  TransferErrorView.notUtf8 => '文件编码不受支持，请保存为 UTF-8',
  TransferErrorView.wrongPassword => '主密码不正确',
  TransferErrorView.invalidKeyFile => '当前密钥文件无效',
  TransferErrorView.unsupportedVersion => '不支持此密码库版本',
  TransferErrorView.encodeFailed => '生成导出文件失败',
};

String fileTransferErrorText(FileErrorView error) => switch (error) {
  FileErrorView.invalidReference => '文件引用已失效，请重新选择',
  FileErrorView.notFound => '找不到所选文件，请确认文件位置',
  FileErrorView.permissionDenied => '没有文件读写权限，请检查权限后重试',
  FileErrorView.tooLarge => '所选文件超过大小限制',
  FileErrorView.alreadyExists => '目标位置已有同名文件，请更换文件名',
  FileErrorView.outcomeUncertain => '无法确认文件是否写入成功，请检查目标位置',
  FileErrorView.unsupported => '当前位置不支持此文件操作',
  FileErrorView.io => '文件读写失败，请检查存储状态后重试',
  FileErrorView.unexpected => '文件操作失败，请稍后重试',
};

String transferFailureText(TransferFailureView failure) => switch (failure) {
  TransferFailureView_Transfer(:final field0) => transferErrorText(field0),
  TransferFailureView_File(:final field0) => fileTransferErrorText(field0),
};

String transferApiErrorText(TransferApiErrorView error) => switch (error) {
  TransferApiErrorView.stale => '密码库已锁定，请重新解锁',
  TransferApiErrorView.busy => '正在处理其他操作，请稍候',
  TransferApiErrorView.readOnly => '当前密码库为只读模式',
  TransferApiErrorView.saveBlocked => '当前密码库存在待处理的保存冲突，请先重新加载',
  TransferApiErrorView.unsavedDraft => '请先保存或放弃当前草稿',
  TransferApiErrorView.notReady => '导入内容尚未就绪，请重新选择文件',
  TransferApiErrorView.wrongPassword => '主密码不正确',
  TransferApiErrorView.invalidSlot => '字段或分组名称无效，请检查后重试',
  TransferApiErrorView.unsupported => '当前位置不支持此操作',
};

String importFooterSummaryText(ImportPreviewView preview) {
  if (preview.noFieldsSelected) return '未选择字段';
  if (preview.importableAttachments > BigInt.zero) {
    return '共 ${preview.importableEntries} 条 · ${preview.importableAttachments} 个附件';
  }
  return '共 ${preview.importableEntries} 条';
}

String? slotSampleText(ImportSlotView slot) {
  if (slot.unimportable == null && slot.target == TargetSlotView.ignore) {
    return null;
  }
  final sample = slot.sample?.trim();
  if (sample != null && sample.isNotEmpty) return sample;
  return switch (slot.unimportable) {
    UnimportableReasonView_PasskeyMissingPrivateKey(:final count) =>
      '原文件不含私钥 · $count 条',
    UnimportableReasonView_AttachmentNotBundled(:final count) =>
      '原文件未内联内容 · $count 条',
    null => null,
  };
}

void tryCancelWorkspaceImport(String session) {
  try {
    workspaceImportCancel(session: session);
  } on Object {
    return;
  }
}
