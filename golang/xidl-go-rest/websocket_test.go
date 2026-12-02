package xidlgorest

import (
	"bufio"
	"context"
	"crypto/sha1"
	"encoding/base64"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"strings"
	"testing"
	"time"
	"unicode/utf8"

	"github.com/gorilla/websocket"
)

func TestWSBidiStreamPreservesUnexpectedCloseErrors(t *testing.T) {
	conn, peer := pipeWebSocket(t)
	defer peer.Close()
	stream := NewWSBidiClient[struct{}, struct{}](conn)
	writeDone := make(chan error, 1)
	go func() {
		writeDone <- writeServerClose(peer, websocket.CloseInternalServerErr, "service failed")
	}()
	var err error
	_, err = stream.Read()
	if writeErr := <-writeDone; writeErr != nil {
		t.Fatal(writeErr)
	}
	var closeErr *websocket.CloseError
	if !errors.As(err, &closeErr) || closeErr.Code != websocket.CloseInternalServerErr {
		t.Fatalf("unexpected close result: %v", err)
	}
}

func TestWSBidiStreamCloseWithErrorSendsCloseFrame(t *testing.T) {
	conn, peer := pipeWebSocket(t)
	frame := make(chan websocketFrame, 1)
	go func() {
		opcode, data, err := readFrame(peer)
		if err != nil {
			frame <- websocketFrame{payload: []byte("read error: " + err.Error())}
			return
		}
		frame <- websocketFrame{opcode: opcode, payload: data}
	}()
	err := NewWSBidiServer[struct{}, struct{}](conn).CloseWithError(
		NewHttpError(http.StatusInternalServerError, "failed"),
	)
	if err != nil {
		t.Fatal(err)
	}
	received := <-frame
	if received.opcode != 0x88 {
		t.Fatalf("frame opcode: %#x", received.opcode)
	}
	payload := received.payload
	if len(payload) < 2 {
		t.Fatalf("invalid close frame: %q", payload)
	}
	code := int(payload[0])<<8 | int(payload[1])
	if code != websocket.CloseInternalServerErr {
		t.Fatalf("close code: %d", code)
	}
	if string(payload[2:]) != "failed" {
		t.Fatalf("close reason: %q", payload[2:])
	}
}

func TestWSBidiStreamCloseWithErrorTruncatesReasonAtUTF8Boundary(t *testing.T) {
	conn, peer := pipeWebSocket(t)
	frame := make(chan websocketFrame, 1)
	go func() {
		opcode, data, err := readFrame(peer)
		frame <- websocketFrame{opcode: opcode, payload: data, err: err}
	}()
	reason := strings.Repeat("a", 122) + "雪"
	if err := NewWSBidiServer[struct{}, struct{}](conn).CloseWithError(errors.New(reason)); err != nil {
		t.Fatal(err)
	}
	received := <-frame
	if received.err != nil {
		t.Fatal(received.err)
	}
	if received.opcode != 0x88 {
		t.Fatalf("frame opcode: %#x", received.opcode)
	}
	if len(received.payload) != 2+122 {
		t.Fatalf("close payload length: %d", len(received.payload))
	}
	if !utf8.Valid(received.payload[2:]) {
		t.Fatal("close reason is invalid UTF-8")
	}
	if string(received.payload[2:]) != strings.Repeat("a", 122) {
		t.Fatalf("close reason: %q", received.payload[2:])
	}
}

type websocketFrame struct {
	opcode  byte
	payload []byte
	err     error
}

func pipeWebSocket(t *testing.T) (*websocket.Conn, net.Conn) {
	t.Helper()
	client, server := net.Pipe()
	t.Cleanup(func() {
		_ = client.Close()
		_ = server.Close()
	})
	handshake := make(chan error, 1)
	go func() {
		request, err := http.ReadRequest(bufio.NewReader(server))
		if err != nil {
			handshake <- err
			return
		}
		key := request.Header.Get("Sec-WebSocket-Key")
		sum := sha1.Sum([]byte(key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"))
		accept := base64.StdEncoding.EncodeToString(sum[:])
		_, err = fmt.Fprintf(
			server,
			"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: %s\r\n\r\n",
			accept,
		)
		handshake <- err
	}()
	dialer := websocket.Dialer{
		NetDialContext: func(context.Context, string, string) (net.Conn, error) {
			return client, nil
		},
	}
	conn, _, err := dialer.DialContext(context.Background(), "ws://example.test/socket", nil)
	if err != nil {
		server.Close()
		t.Fatal(err)
	}
	if err := <-handshake; err != nil {
		conn.Close()
		server.Close()
		t.Fatal(err)
	}
	deadline := time.Now().Add(5 * time.Second)
	if err := client.SetDeadline(deadline); err != nil {
		conn.Close()
		server.Close()
		t.Fatal(err)
	}
	if err := server.SetDeadline(deadline); err != nil {
		conn.Close()
		server.Close()
		t.Fatal(err)
	}
	return conn, server
}

func writeServerClose(peer net.Conn, code int, reason string) error {
	payload := append([]byte{byte(code >> 8), byte(code)}, []byte(reason)...)
	_, err := peer.Write(append([]byte{0x88, byte(len(payload))}, payload...))
	return err
}

func readFrame(peer net.Conn) (byte, []byte, error) {
	header := make([]byte, 2)
	if _, err := io.ReadFull(peer, header); err != nil {
		return 0, nil, err
	}
	length := int64(header[1] & 0x7f)
	if length == 126 {
		extended := make([]byte, 2)
		if _, err := io.ReadFull(peer, extended); err != nil {
			return 0, nil, err
		}
		length = int64(extended[0])<<8 | int64(extended[1])
	} else if length == 127 {
		return 0, nil, errors.New("test close frame is unexpectedly large")
	}
	var mask [4]byte
	if header[1]&0x80 != 0 {
		if _, err := io.ReadFull(peer, mask[:]); err != nil {
			return 0, nil, err
		}
	}
	payload := make([]byte, length)
	if _, err := io.ReadFull(peer, payload); err != nil {
		return 0, nil, err
	}
	if header[1]&0x80 != 0 {
		for index := range payload {
			payload[index] ^= mask[index%4]
		}
	}
	return header[0], payload, nil
}
