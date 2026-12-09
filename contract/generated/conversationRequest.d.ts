export type Action = {
  operation: "send";
  text: string;
};

export interface Request {
  action: Action;
  requestId: string;
}
