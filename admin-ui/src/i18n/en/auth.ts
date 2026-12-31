export default {
  tagline: "Your shop on your own server",
  email: "E-mail",
  password: "Password",
  newPassword: "New password",
  name: "Your name",
  passwordHint: "At least 10 characters. A few random words are easier to remember than symbols.",
  signIn: "Sign in",
  signInTitle: "Sign in to the shop",
  sessionEnded: "The session has ended. Sign in again, and you will continue from the same place.",
  forgot: "Forgot the password? Ask a colleague who manages employees for a new link.",
  /** `time` is like "in 30 seconds". */
  retryIn: (time: string) => `You can try again ${time}.`,
  codeTitle: "Two-factor sign-in",
  codeText:
    "Enter the 6 digits from the authenticator app on your phone. If you do not have the phone, enter one of the recovery codes.",
  code: "Code",
  enter: "Continue",
  otherAccount: "Sign in as someone else",
  setupTitle: "Create the owner",
  setupText: "You will be the first person here, with full access. Colleagues can be invited later.",
  setupAction: "Create and sign in",
  inviteTitle: "Welcome to the team",
  inviteText: (name: string) => `${name}, set a password, and you can start working.`,
  inviteAction: "Set the password and sign in",
  resetTitle: "A new password",
  resetText: "Set a new password. You will be signed out on all other devices.",
  resetAction: "Save and sign in",
  linkBadTitle: "This link no longer works",
  linkBadText:
    "Links work once and only for three days. Ask the person who sent it for a new one. If you have already used it, just sign in.",
  linkEmptyTitle: "Open the link once more",
  linkEmptyText:
    "For safety the secret part of the link is removed from the address right away, so after reloading the page the link has to be opened again.",
  toSignIn: "To the sign-in page",
  asOther: (email: string) =>
    `You are signed in as ${email}. After this step you will continue as the person the link was made for.`,

  confirmTitle: "Is it still you?",
  confirmText: "This action is dangerous, so enter your password. After that we will finish what you have started.",
  confirmAction: "Confirm",
  mfaNeededTitle: "Two-factor sign-in is needed first",
  mfaNeededText:
    "This action opens the way to money, access or code, so a password alone is not enough. Set up two-factor sign-in now — it takes a minute, and then we will finish what you have started.",
};
