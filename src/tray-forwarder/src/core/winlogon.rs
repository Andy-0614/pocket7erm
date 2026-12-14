// rust 1.96 + windows-sys 0.101
// Windows：用帳號密碼以另一個使用者的身分啟動 shell（CreateProcessWithLogonW）。
// 這個 API 不能接 ConPTY，所以輸入輸出走一般管線，終端機畫面由 login_session 補上行編輯。

use std::fs::File;
use std::os::windows::io::FromRawHandle;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
	CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, TRUE,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
	CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessWithLogonW, LOGON_WITH_PROFILE,
	PROCESS_INFORMATION, STARTF_USESHOWWINDOW, STARTF_USESTDHANDLES, STARTUPINFOW,
	TerminateProcess,
};

/// 以別的使用者身分跑起來的子程序。丟掉就結束它。
pub struct Logon {
	pub stdin: File,
	pub stdout: File,
	process: HANDLE,
}

// HANDLE 是裸指標，但只被這個物件持有，可以跨執行緒搬。
unsafe impl Send for Logon {}

impl Drop for Logon {
	fn drop(&mut self) {
		unsafe {
			TerminateProcess(self.process, 1);
			CloseHandle(self.process);
		}
	}
}

fn wide(text: &str) -> Vec<u16> {
	text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 建一條管線。回傳 (讀端, 寫端)。呼叫者再把「給子程序的那端」設成可繼承。
fn make_pipe() -> Result<(HANDLE, HANDLE), u32> {
	let attributes = SECURITY_ATTRIBUTES {
		nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
		lpSecurityDescriptor: null_mut(),
		bInheritHandle: TRUE,
	};
	let mut read: HANDLE = null_mut();
	let mut write: HANDLE = null_mut();
	let ok = unsafe { CreatePipe(&mut read, &mut write, &attributes, 0) };
	if ok == 0 {
		return Err(unsafe { windows_sys::Win32::Foundation::GetLastError() });
	}
	Ok((read, write))
}

/// 用 user 與 password 登入本機帳號並啟動 command_line。失敗回傳 Windows 錯誤碼
/// （1326 是帳號或密碼錯誤）。密碼只在這個呼叫裡用，不存、不記錄。
pub fn spawn_as(
	user: &str,
	password: &str,
	command_line: &str,
	cwd: Option<&str>,
) -> Result<Logon, u32> {
	// 子程序的 stdin：我們寫、它讀。子程序的 stdout：它寫、我們讀
	let (child_stdin, our_stdin) = make_pipe()?;
	let (our_stdout, child_stdout) = make_pipe()?;
	unsafe {
		// 我們自己這端不能被子程序繼承
		SetHandleInformation(our_stdin, HANDLE_FLAG_INHERIT, 0);
		SetHandleInformation(our_stdout, HANDLE_FLAG_INHERIT, 0);
	}

	let user_w: Vec<u16> = wide(user);
	let domain_w: Vec<u16> = wide(".");
	let password_w: Vec<u16> = wide(password);
	let mut command_w: Vec<u16> = wide(command_line);
	let cwd_w: Option<Vec<u16>> = cwd.map(wide);

	let mut startup: STARTUPINFOW = unsafe { std::mem::zeroed() };
	startup.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
	startup.dwFlags = STARTF_USESTDHANDLES | STARTF_USESHOWWINDOW;
	startup.wShowWindow = 0; // SW_HIDE
	startup.hStdInput = child_stdin;
	startup.hStdOutput = child_stdout;
	startup.hStdError = child_stdout;
	let mut info: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };

	let created = unsafe {
		CreateProcessWithLogonW(
			user_w.as_ptr(),
			domain_w.as_ptr(),
			password_w.as_ptr(),
			LOGON_WITH_PROFILE,
			null(),
			command_w.as_mut_ptr(),
			CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
			null(),
			cwd_w.as_ref().map_or(null(), |text| text.as_ptr()),
			&startup,
			&mut info,
		)
	};
	let error: u32 = if created == 0 {
		unsafe { windows_sys::Win32::Foundation::GetLastError() }
	} else {
		0
	};
	unsafe {
		// 給子程序的那兩端，我們這邊用完就關
		CloseHandle(child_stdin);
		CloseHandle(child_stdout);
	}
	if created == 0 {
		unsafe {
			CloseHandle(our_stdin);
			CloseHandle(our_stdout);
		}
		return Err(error);
	}
	unsafe {
		CloseHandle(info.hThread);
		Ok(Logon {
			stdin: File::from_raw_handle(our_stdin as _),
			stdout: File::from_raw_handle(our_stdout as _),
			process: info.hProcess,
		})
	}
}
