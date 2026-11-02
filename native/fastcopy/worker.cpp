// SPDX-License-Identifier: GPL-3.0-only
// CAM's separate-process adapter for the pinned FastCopy GPL 3.x core.
#include "fastcopy.h"
#include <atomic>
#include <string>
#include <io.h>
#include <fcntl.h>

static constexpr UINT kNotify = WM_APP + 20;
static bool finished = false;
static std::atomic<bool> cancelled(false);
static std::wstring lastError;
static std::wstring errorPath;
static DWORD errorCode = 0;

static std::wstring CorePath(const wchar_t* value) {
  std::wstring path(value);
  for (auto& c : path) if (c == L'/') c = L'\\';
  if (_wcsnicmp(path.c_str(), L"\\\\?\\UNC\\", 8) == 0)
    return L"\\\\" + path.substr(8);
  if (_wcsnicmp(path.c_str(), L"\\\\?\\", 4) == 0)
    return path.substr(4);
  return path;
}

class CamApp : public TApp {
 public:
  CamApp(HINSTANCE instance) : TApp(instance, nullptr, SW_HIDE) {}
  void InitWindow() override {}
};

class CamFastCopy : public FastCopy {
 public:
  std::string VerifiedHash(bool emptySource) {
    // FastCopy counts zero-byte verification but does not populate dstDigest.
    if (emptySource) return "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    char hex[65] = {};
    bin2hexstr(dstDigest.val, SHA256_SIZE, hex);
    return hex;
  }
};

static std::string JsonString(const std::wstring& value) {
  std::string escaped;
  for (const unsigned char c : std::string(WtoU8(value.c_str()))) {
    if (c == '"' || c == '\\') { escaped += '\\'; escaped += c; }
    else if (c == '\n') escaped += "\\n";
    else if (c == '\r') escaped += "\\r";
    else if (c < 32) escaped += ' ';
    else escaped += c;
  }
  return escaped;
}

static void PrintError(const std::wstring& error) {
  printf("{\"event\":\"error\",\"message\":\"%s\",\"path\":\"%s\",\"winError\":%lu}\n",
    JsonString(error).c_str(), JsonString(errorPath).c_str(), errorCode);
  fflush(stdout);
}

static LRESULT CALLBACK NotifyProc(HWND hwnd, UINT msg, WPARAM w, LPARAM l) {
  if (msg == kNotify) {
    if (w == FastCopy::END_NOTIFY) finished = true;
    if (w == FastCopy::CONFIRM_NOTIFY) {
      auto confirm = reinterpret_cast<FastCopy::Confirm*>(l);
      lastError = confirm->message;
      errorPath = confirm->path ? confirm->path : L"";
      errorCode = confirm->err_code;
      confirm->result = FastCopy::Confirm::CANCEL_RESULT;
    }
    return 0;
  }
  return DefWindowProcW(hwnd, msg, w, l);
}

int wmain(int argc, wchar_t** argv) {
  _setmode(_fileno(stdout), _O_BINARY);
  _setmode(_fileno(stdin), _O_BINARY);
  if (argc == 2 && wcscmp(argv[1], L"--version") == 0) {
    puts("{\"protocol\":1,\"adapter\":2,\"engine\":\"FastCopy GPL 3.x\",\"commit\":\"72655443c775af09a69cc2fd2aa6a602b4d987c9\"}");
    return 0;
  }
  if (argc != 3) { PrintError(L"Expected source file and empty staging directory"); return 2; }
  CamApp app(GetModuleHandleW(nullptr));
  SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX);
  const std::wstring sourcePath = CorePath(argv[1]);
  const std::wstring stagePath = CorePath(argv[2]);
  const DWORD attr = GetFileAttributesW(sourcePath.c_str());
  if (attr == INVALID_FILE_ATTRIBUTES || (attr & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT))) {
    errorCode = attr == INVALID_FILE_ATTRIBUTES ? GetLastError() : ERROR_INVALID_PARAMETER;
    errorPath = sourcePath;
    PrintError(L"Source is not a regular file"); return 3;
  }
  const DWORD destAttr = GetFileAttributesW(stagePath.c_str());
  if (destAttr == INVALID_FILE_ATTRIBUTES || !(destAttr & FILE_ATTRIBUTE_DIRECTORY) ||
      (destAttr & FILE_ATTRIBUTE_REPARSE_POINT)) {
    errorCode = destAttr == INVALID_FILE_ATTRIBUTES ? GetLastError() : ERROR_INVALID_PARAMETER;
    errorPath = stagePath;
    PrintError(L"Staging directory is invalid"); return 3;
  }
  WIN32_FIND_DATAW found = {};
  const std::wstring wildcard = stagePath + L"\\*";
  HANDLE find = FindFirstFileW(wildcard.c_str(), &found);
  bool empty = true;
  if (find != INVALID_HANDLE_VALUE) {
    do { if (wcscmp(found.cFileName, L".") && wcscmp(found.cFileName, L"..")) empty = false; }
    while (FindNextFileW(find, &found));
    FindClose(find);
  } else {
    errorCode = GetLastError(); errorPath = stagePath;
    PrintError(L"Cannot enumerate staging directory"); return 3;
  }
  if (!empty) { PrintError(L"Staging directory must be empty"); return 3; }
  WNDCLASSW wc = {};
  wc.lpfnWndProc = NotifyProc;
  wc.hInstance = GetModuleHandleW(nullptr);
  wc.lpszClassName = L"CAMFastCopyWorker";
  RegisterClassW(&wc);
  HWND hwnd = CreateWindowW(wc.lpszClassName, L"", 0, 0, 0, 0, 0, HWND_MESSAGE, nullptr, wc.hInstance, nullptr);
  if (!hwnd) { PrintError(L"Cannot create notification window"); return 4; }
  auto engine = std::make_unique<CamFastCopy>();
  FastCopy::Info info = {};
  info.mode = FastCopy::DIFFCP_MODE;
  info.overWrite = FastCopy::BY_NAME;
  info.flags = FastCopy::LISTING;
  info.verifyFlags = FastCopy::VERIFY_FILE | FastCopy::VERIFY_SHA256;
  info.bufSize = 64 * MB;
  info.maxOvlSize = MB;
  info.maxOvlNum = 4;
  info.maxOpenFiles = 8;
  info.maxAttrSize = info.maxDirSize = info.maxMoveSize = info.maxDigestSize = 8 * MB;
  info.nbMinSizeNtfs = info.nbMinSizeFat = 64 * KB;
  info.minSizeFilter = info.maxSizeFilter = -1;
  info.maxRunNum = 1;
  info.hNotifyWnd = hwnd;
  info.uNotifyMsg = kNotify;
  PathArray sources, destinations, includes, excludes;
  sources.RegisterPath(sourcePath.c_str());
  const std::wstring destination = stagePath + L"\\";
  destinations.RegisterPath(destination.c_str());
  TransInfo trans = {};
  // Upstream's default nullptr filters are not actually accepted by its core.
  if (!engine->RegisterInfo(&sources, &destinations, &info, &includes, &excludes) ||
      !engine->Start(&trans)) {
    PrintError(lastError.empty() ? L"FastCopy initialization failed" : lastError);
    DestroyWindow(hwnd); return 5;
  }
  const HANDLE input = GetStdHandle(STD_INPUT_HANDLE);
  ULONGLONG last = 0;
  bool abortSent = false;
  while (!finished) {
    // Poll, rather than block in a CRT read thread. Dart's inherited pipes can
    // be overlapped handles for which CancelSynchronousIo cannot unblock _read.
    DWORD available = 0;
    if (!PeekNamedPipe(input, nullptr, 0, nullptr, &available, nullptr)) {
      cancelled = true;
    } else if (available) {
      char command = 0;
      DWORD read = 0;
      if (!ReadFile(input, &command, 1, &read, nullptr) || !read || command == 'c')
        cancelled = true;
    }
    MSG message;
    while (PeekMessageW(&message, nullptr, 0, 0, PM_REMOVE)) {
      TranslateMessage(&message); DispatchMessageW(&message);
    }
    if (cancelled && !abortSent) { engine->Aborting(); abortSent = true; }
    if (GetTickCount64() - last >= 100) {
      engine->GetTransInfo(&trans);
      printf("{\"event\":\"progress\",\"copied\":%lld,\"verified\":%lld}\n",
        trans.total.writeTrans, trans.total.verifyTrans);
      fflush(stdout); last = GetTickCount64();
    }
    MsgWaitForMultipleObjects(0, nullptr, FALSE, 20, QS_ALLINPUT);
  }
  engine->GetTransInfo(&trans);
  const bool ok = !cancelled && !engine->IsAborting() &&
    trans.total.writeFiles == 1 && trans.total.verifyFiles == 1 &&
    trans.total.allErrFiles == 0 && trans.total.allErrDirs == 0 &&
    trans.total.rErrFiles == 0 && trans.total.wErrFiles == 0;
  WIN32_FILE_ATTRIBUTE_DATA sourceData = {};
  const bool emptySource = GetFileAttributesExW(sourcePath.c_str(), GetFileExInfoStandard, &sourceData) &&
    sourceData.nFileSizeHigh == 0 && sourceData.nFileSizeLow == 0;
  const std::string hash = ok ? engine->VerifiedHash(emptySource) : "";
  if (!ok) PrintError(lastError.empty() ? L"FastCopy copy or SHA-256 verification failed" : lastError);
  engine->End(); engine.reset(); DestroyWindow(hwnd);
  if (!ok) return abortSent ? 20 : 6;
  printf("{\"event\":\"done\",\"sha256\":\"%s\",\"verified\":true}\n", hash.c_str());
  fflush(stdout);
  return 0;
}
