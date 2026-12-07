@cam @reach @advisor
Feature: Tool Reach Inspection and Machinability Advisor Diagnostics
  As a CNC Machinist
  I want tool reach inspection to flag tight concave corners, blocked holes, flute-length limits, and stickout limits, and the Machinability Advisor to diagnose spindle-power stall, cut-depth deflection, and deep helical-bore hazards with one-click fixes
  So that tooling and cutting parameters are verified before machining begins

  Scenario: Tool reach inspection flags tight concave corners and blocked holes for an oversized cutter and clears them for a smaller cutter
    Given a 3D pocket with a tight concave corner fillet and a 2D sketch with rounded corners and a small hole
    When I inspect tool reach with an oversized flat endmill
    And I inspect tool reach with a smaller flat endmill
    Then tool reach inspection flags tight concave corners and the blocked hole for the oversized cutter
    And tool reach inspection clears all reach issues for the smaller cutter

  Scenario: Tool reach inspection flags flute-length and stickout limits on a deep pocket while clearing a relieved-neck cutter
    Given a deep 3D pocket exceeding a standard cutter's flute length and stickout
    When I inspect tool reach with a short-flute cutter
    And I inspect tool reach with a short-stickout cutter
    And I inspect tool reach with a relieved-neck cutter
    Then tool reach inspection flags a flute-length warning for the short-flute cutter
    And tool reach inspection flags a critical stickout error for the short-stickout cutter
    And tool reach inspection clears all reach issues for the relieved-neck cutter

  Scenario: The Machinability Advisor flags spindle-power stall on a lower-power machine that passes on a higher-power mill and clears deflection hazards once cut depth is reduced
    Given a facing operation with excessive cut depth on a desktop router and a heavy slotting operation evaluated on both a lower-power machine and a higher-power mill
    When I run the Machinability Advisor on the facing operation
    And I reduce the facing cut depth
    And I re-run the Machinability Advisor on the facing operation
    And I run the Machinability Advisor on the heavy slotting operation for the lower-power machine
    And I run the Machinability Advisor on the heavy slotting operation for the higher-power mill
    Then the initial facing analysis flags a critical machinability hazard
    And reducing the facing cut depth clears the machinability hazard
    And the lower-power machine flags a critical spindle-power stall
    And the higher-power mill reports no spindle-power stall

  Scenario: The Machinability Advisor flags inner-arc overload, full-depth finish, and chip-evacuation hazards on deep helical bores, and applying its recommended fixes clears all hazards
    Given a deep helical bore operation in aluminum without inner-arc feed compensation, with a full-depth finish pass, and without chip-clearing retracts
    When I run the Machinability Advisor on the deep helical bore
    And I apply all recommended Machinability Advisor fixes
    Then the initial Machinability Advisor report flags inner-arc overload, full-depth finish, and chip-evacuation hazards
    And applying the recommended fixes clears all deep helical bore hazards
