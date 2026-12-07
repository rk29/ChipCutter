@gui @expressions
Feature: Formula Expression Input and Unit Conversion
  As a CNC Machinist
  I want formula expression inputs to evaluate mixed-unit arithmetic and cutting tool or stock variables accurately while rejecting invalid syntax safely
  So that I can enter shop measurements in either millimeters or inches without corrupting existing parameters

  Scenario: Entering mixed-unit and variable formula expressions evaluates exact lengths, while invalid expression syntax reports an error without corrupting the value
    Given a formula expression input configured with generated cutting tool and stock variables
    When I enter valid mixed-unit and variable formula expressions into the input
    And I enter an invalid formula expression into the input
    Then the valid mixed-unit and variable expressions evaluate to exact lengths
    And the invalid formula expression reports an error without corrupting the stored value
