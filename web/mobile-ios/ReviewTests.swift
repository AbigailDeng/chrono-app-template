import XCTest

final class ReviewTests: XCTestCase {
    @MainActor func testReview() {
        continueAfterFailure = false
        let safari = XCUIApplication(bundleIdentifier: "com.apple.mobilesafari")
        safari.activate()
        let web = safari.webViews.firstMatch
        let device = XCUIDevice.shared
        device.orientation = .portrait
        defer { device.orientation = .portrait }

        func snapshot(_ name: String) {
            let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
            attachment.name = name
            attachment.lifetime = .keepAlways
            add(attachment)
        }
        func inBounds(_ control: XCUIElement) {
            XCTAssertTrue(control.waitForExistence(timeout: 8))
            let rect = control.frame
            XCTAssertGreaterThan(rect.width, 0)
            XCTAssertGreaterThanOrEqual(rect.minX, web.frame.minX - 1)
            XCTAssertLessThanOrEqual(rect.maxX, web.frame.maxX + 1)
        }

        let language = web.buttons["English"]
        XCTAssertTrue(language.waitForExistence(timeout: 25))
        let hint = safari.buttons["xmark.circle.fill"].firstMatch
        if hint.waitForExistence(timeout: 2) { hint.tap() }
        let heading = web.staticTexts["素材审核"]
        inBounds(heading)
        let originalFrame = heading.frame
        snapshot("01-zh")

        language.tap()
        let chinese = web.buttons["简体中文"]
        inBounds(chinese)
        let approve = web.buttons["Approve"]
        inBounds(approve)
        snapshot("02-en")
        device.orientation = .landscapeLeft
        inBounds(chinese)
        inBounds(approve)
        XCTAssertGreaterThan(web.frame.width, web.frame.height)
        snapshot("03-landscape")
        device.orientation = .portrait
        inBounds(chinese)
        XCTAssertLessThan(web.frame.width, web.frame.height)

        web.swipeUp()
        let field = web.textFields["Poster headline"]
        inBounds(field)
        field.tap()
        let keyboard = safari.keyboards.firstMatch
        XCTAssertTrue(keyboard.waitForExistence(timeout: 5))
        field.typeText("73")
        XCTAssertTrue((field.value as? String)?.contains("73") == true)
        XCTAssertLessThanOrEqual(field.frame.maxY, keyboard.frame.minY)
        snapshot("04-keyboard")
        web.staticTexts["Poster preview"].tap()
        XCTAssertTrue(keyboard.waitForNonExistence(timeout: 5))
        approve.tap()
        let undo = web.buttons["Undo review"]
        let receipt = web.staticTexts["demo_review_approved"]
        inBounds(undo)
        XCTAssertTrue(receipt.waitForExistence(timeout: 5))
        snapshot("05-approve")
        device.orientation = .landscapeLeft
        inBounds(undo)
        XCTAssertGreaterThan(web.frame.width, web.frame.height)
        XCTAssertTrue(receipt.exists, "Rotation lost the approval")
        snapshot("06-approved-landscape")
        device.orientation = .portrait
        inBounds(undo)
        XCTAssertLessThan(web.frame.width, web.frame.height)
        let error = web.buttons["Test error capture"]
        inBounds(error)
        error.tap()
        let exception = web.staticTexts["$exception"]
        XCTAssertTrue(exception.waitForExistence(timeout: 5))
        web.swipeUp()
        XCTAssertTrue(exception.isHittable, "The error receipt is hidden")
        snapshot("07-error")
        web.swipeUp()
        let panel = web.staticTexts["Page performance"]
        XCTAssertTrue(panel.waitForExistence(timeout: 5))
        let timing = web.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", " ms")).firstMatch
        XCTAssertTrue(timing.waitForExistence(timeout: 5), "No performance measurement")
        snapshot("08-vitals")

        print("Chinese heading frame", originalFrame)
        // Four CJK characters. Oversized boxes can pass accessibility text checks.
        XCTAssertLessThan(originalFrame.width, originalFrame.height * 6, "Inspect Chinese glyphs in 01-zh")
    }
}
