@post @gcode @rotary
Feature: Multi-Operation Rotary Inter-Op Unwind Alignment and ReplaceX Rotary-Wrap Mapping
  As a CNC Machinist
  I want consecutive continuous 4th-axis rotary operations to transition without spurious full-revolution unwinds and rotary-wrap profiles configured for ReplaceX to map circumferential motion onto the X axis
  So that 4th-axis jobs run smoothly without wasted unwinds and swapped-X controllers receive valid linear coordinates

  Scenario: Posting consecutive continuous 4th-axis rotary operations avoids spurious full-revolution unwinds between operations
    Given a rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And two consecutive continuous-spiral rotary operations with a ball-nose cutter
    When I generate toolpaths for the setup
    And I post G-code for the setup
    Then the posted multi-operation continuous rotary G-code transitions between operations without a spurious full-revolution unwind

  Scenario: Posting a continuous spiral rotary-wrap setup with ReplaceX maps rotary motion onto the X axis
    Given a prismatic-block 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-2-linear operation with a ball-nose cutter
    And the rotary setup uses a continuous spiral pass
    When I generate toolpaths for the setup
    And I post G-code using a replace-x rotary-wrap post-processor
    Then the posted ReplaceX rotary-wrap G-code maps circumferential motion onto the X axis without raw rotary axis commands

  Scenario: Posting an indexed 3-plus-1 rotary-wrap setup with ReplaceX maps rotary index moves onto the X axis
    Given a rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And an indexed 3-plus-1 rotary setup with operations at distinct angles
    When I generate toolpaths for the setup
    And I post G-code using a replace-x rotary-wrap post-processor
    Then the posted ReplaceX rotary-wrap G-code maps circumferential motion onto the X axis without raw rotary axis commands
