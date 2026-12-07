@setups @rotary
Feature: 4th-Axis Rotary Setup Configuration
  As a CNC Machinist
  I want enabling a 4th-axis rotary setup to establish the rotary centerline, clearance radius, and chuck keep-out zone and reject rotary operations on 3-axis setups
  So that 4th-axis rotary jobs have safe clearance envelopes and cannot be assigned to standard 3-axis setups

  Scenario: Enabling a 4th-axis rotary setup establishes the rotary centerline, clearance radius, and chuck keep-out zone
    Given a 3D part model inside cylindrical stock with generated dimensions
    When I enable a 4th-axis rotary setup with generated axis, centerline offset, clearance offset, and chuck dimensions
    Then the resolved setup establishes the expected rotary centerline, clearance radius outside the stock, and chuck keep-out zone

  Scenario: Assigning a 4th-axis rotary operation to a standard 3-axis setup is rejected during validation
    Given a standard 3-axis setup with a 3D part model
    When I assign a 4th-axis rotary operation to the 3-axis setup
    And I validate the project
    Then project validation fails with a rotary setup requirement error
