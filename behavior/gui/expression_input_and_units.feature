@gui @expressions
Feature: Formula Expression Input and Unit Conversion
  As a CNC Machinist
  I want formula expression inputs to evaluate mixed-unit arithmetic and cutting tool or stock variables accurately while rejecting invalid syntax safely
  So that I can enter shop measurements in either millimeters or inches without corrupting existing parameters

  Scenario: Entering mixed-unit and variable formula expressions evaluates exact millimeter lengths
    Given a formula expression input configured with generated cutting tool and stock variables
    When I enter valid-mixed-unit-and-variable-formulas into the input
    Then the valid mixed-unit and variable expressions evaluate to exact lengths

  Scenario: Entering invalid formula expression syntax reports an error without corrupting the stored value
    Given a formula expression input configured with generated cutting tool and stock variables
    When I enter invalid-formula-expression into the input
    Then the invalid formula expression reports an error without corrupting the stored value
